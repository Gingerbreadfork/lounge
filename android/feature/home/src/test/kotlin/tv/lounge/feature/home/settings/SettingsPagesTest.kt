package tv.lounge.feature.home.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.core.RowSize
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LoungeVisuals
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerStatus
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.R
import tv.lounge.feature.home.about.UpdateWord
import tv.lounge.feature.home.larger
import tv.lounge.feature.home.menuItemsFor
import tv.lounge.feature.home.screensaver.TvScreensaver
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testSnapshot
import tv.lounge.feature.home.testTile
import tv.lounge.feature.home.title
import tv.lounge.feature.home.tv.canStartWith
import tv.lounge.feature.home.tv.inputsOf

/** Settings as a list of pages: what each holds, where focus lands on the way back, and what the newer switches do. */
@RunWith(RobolectricTestRunner::class)
class SettingsPagesTest {
    @get:Rule val rule = createComposeRule()

    private val context = ApplicationProvider.getApplicationContext<android.content.Context>()
    private val prefs = Prefs(context)
    private val opened = mutableListOf<SettingsSection>()
    private var liteOpened = 0

    private fun show(section: SettingsSection?, cameFrom: Overlay? = null, ui: Prefs.UiPrefs = Prefs.UiPrefs()) {
        val first = FocusRequester()
        rule.setContent {
            LoungeTheme {
                Column {
                    QuickSettingsSheet(
                        prefs = prefs,
                        section = section,
                        onSection = { opened += it },
                        ui = ui,
                        theme = Prefs.Theme.Dusk,
                        sounds = true,
                        lite = null,
                        reducedMotion = null,
                        showMobileApps = false,
                        isDefaultHome = true,
                        enabledChannels = 0,
                        enabledPlugins = 2,
                        diagnostics = { error("not asked for") },
                        onSetTheme = {},
                        onSetSounds = {},
                        onLite = { liteOpened++ },
                        onSetReducedMotion = {},
                        onSetShowMobileApps = {},
                        onRequestPermission = {},
                        say = {},
                        onChannels = {},
                        onRows = {},
                        rowsSummary = "All shown",
                        onGroups = {},
                        groupsSummary = "None",
                        recentApps = 5,
                        onSetRecentApps = {},
                        onPlugins = {},
                        onCompanion = {},
                        companionOn = false,
                        onRecheckHome = {},
                        onPowerSetup = {},
                        powerStatus = PowerStatus.NotPaired,
                        onAmbient = {},
                        screensaver = { TvScreensaver.Lounge },
                        onSetupAgain = {},
                        onAbout = {},
                        onDonate = {},
                        onUpdates = {},
                        updateStatus = UpdateWord(R.string.updates_word_up_to_date),
                        firstFocus = first,
                        cameFrom = cameFrom,
                    )
                }
            }
        }
        rule.runOnIdle { runCatching { first.requestFocus() } }
        rule.waitForIdle()
    }

    /** Presses OK on the row with this title. */
    private fun press(title: String) =
        rule.onNode(hasClickAction() and hasAnyDescendant(hasText(title))).performSemanticsAction(SemanticsActions.OnClick)

    private fun shows(vararg titles: String) = titles.forEach { rule.onNode(hasText(it)).assertExists() }

    /** The rows with these titles are all there, one under the other in this order. */
    private fun showsInOrder(vararg titles: String) {
        val tops = titles.map { rule.onNode(hasText(it)).fetchSemanticsNode().positionInRoot.y }
        assertEquals(titles.toList(), titles.zip(tops).sortedBy { it.second }.map { it.first })
    }

    @Test
    fun settingsOpensOnAShortListOfPages() {
        show(null)
        showsInOrder("Home screen", "Kids mode", "Look", "Remote and sounds", "Plugins", "Notifications", "Phone companion", "Ask AI", "Access", "This TV", "About and updates", "What's new")
        // Each page says what is in it, and none of a page's rows is on the list.
        shows("Theme, background, sizes, the clock and the screensaver")
        rule.onNode(hasText("Theme")).assertDoesNotExist()
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("Home screen")).or(hasText("Home screen")))
        press("Look")
        assertEquals(listOf(SettingsSection.Look), opened)
    }

    @Test
    fun eachPageHoldsItsOwnRows() {
        show(SettingsSection.Home)
        showsInOrder("Rows", "App groups", "Channels from apps", "Your apps", "The Stage", "Apps only", "Phone apps in All apps", "When the TV starts")
        rule.onNode(hasText("Theme")).assertDoesNotExist()
    }

    @Test
    fun theLookPageHoldsTheSizesTheClockAndTheScreensaver() {
        show(SettingsSection.Look)
        showsInOrder("Theme", "Background", "Text size", "Tile size", "Clock", "Holiday logos", "Screensaver", "Lite mode", "Reduce motion")
    }

    @Test
    fun theRemotePageHoldsTheHoldTimeItsHintAndTheSounds() {
        show(SettingsSection.Remote)
        showsInOrder("Hold time for OK", "Hold OK hint", "Remote buttons", "Sounds")
    }

    @Test
    fun theAboutPageHoldsLoungeItself() {
        show(SettingsSection.Lounge)
        showsInOrder("Updates", "About Lounge", "Support Lounge", "Run the setup steps again", "Diagnostics", "Restart Lounge", "Remove Lounge")
    }

    @Test
    fun theAccessPageHoldsWhatLoungeMayDo() {
        show(SettingsSection.Access)
        shows("Default home screen", "Power Setup")
        rule.onNode(hasText("Language")).assertDoesNotExist()
    }

    @Test
    fun theTvPageOpensOnLanguage() {
        show(SettingsSection.ThisTv)
        shows("Language")
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("Language")).or(hasText("Language")))
    }

    @Test
    fun whatTheTvNoLongerHasCannotBeStartedWith() {
        val snapshot = testSnapshot(allApps = listOf(testTile("app:tv.kodi", title = "Kodi")))
        assertTrue(canStartWith(snapshot, "open:app:tv.kodi"))
        assertFalse(canStartWith(snapshot, "open:app:tv.gone"))
    }

    @Test
    fun backFromAPageLandsOnItsRowInTheList() {
        show(null, cameFrom = Overlay.SettingsPage(SettingsSection.ThisTv))
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("This TV")).or(hasText("This TV")))
    }

    @Test
    fun backFromASheetLandsOnTheRowThatOpenedIt() {
        show(SettingsSection.Look, cameFrom = Overlay.Ambient)
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("Screensaver")).or(hasText("Screensaver")))
    }

    @Test
    fun liteModeOpensASheetOfItsOwn() {
        show(SettingsSection.Look)
        press("Lite mode")
        assertEquals(1, liteOpened)
    }

    @Test
    fun backFromTheLiteSheetLandsOnItsRow() {
        show(SettingsSection.Look, cameFrom = Overlay.Lite)
        rule.onNode(isFocused()).assert(hasAnyDescendant(hasText("Lite mode")).or(hasText("Lite mode")))
    }

    private fun showLite(lite: Boolean?, kept: Set<Prefs.LiteKeep>, visuals: LoungeVisuals, movingLight: Boolean = true, keeps: MutableList<Pair<Prefs.LiteKeep, Boolean>> = mutableListOf()) {
        val first = FocusRequester()
        rule.setContent {
            LoungeTheme(visuals = visuals) {
                Column { LiteSheet(lite = lite, kept = kept, onSetLite = {}, onKeep = { k, on -> keeps += k to on }, firstFocus = first, movingLight = movingLight) }
            }
        }
        rule.waitForIdle()
    }

    @Test
    fun theLiteSheetHasLiteModeThenASwitchForEachThingItLeavesOut() {
        val keeps = mutableListOf<Pair<Prefs.LiteKeep, Boolean>>()
        showLite(lite = null, kept = setOf(Prefs.LiteKeep.Fades), visuals = LoungeVisuals.Lite, keeps = keeps)
        showsInOrder("Automatic", "Turned off in Lite mode", "Moving light and live backgrounds", "Light behind the focused tile", "Fades", "Screensaver movement", "Now playing bars", "Preloaded rows")
        shows("Currently on for this TV, to keep it fast")
        rule.onNode(hasText("Lite mode is off, so all of these are shown. These choices apply when it's on.")).assertDoesNotExist()
        press("Fades")
        press("Now playing bars")
        assertEquals(listOf(Prefs.LiteKeep.Fades to false, Prefs.LiteKeep.NowPlayingBars to true), keeps)
    }

    @Test
    fun theLiteSheetSaysWhenItsSwitchesChangeNothingAndWhatThisTvCannotDo() {
        val keeps = mutableListOf<Pair<Prefs.LiteKeep, Boolean>>()
        showLite(lite = false, kept = emptySet(), visuals = LoungeVisuals.TierB, movingLight = false, keeps = keeps)
        shows("Lite mode is off, so all of these are shown. These choices apply when it's on.", "Needs Android 13 or later. This TV has an older version.")
        press("Moving light and live backgrounds")
        assertEquals(emptyList<Pair<Prefs.LiteKeep, Boolean>>(), keeps)
    }

    @Test
    fun aSwitchIsSavedWhenItsRowIsPressed() {
        show(SettingsSection.Look, ui = Prefs.UiPrefs(showClock = true))
        try {
            press("Clock")
            rule.waitUntil(5_000) { runBlocking { !prefs.all.first().showClock } }
        } finally {
            // The store is shared by every test here, so it is left as a new TV has it.
            runBlocking { prefs.setShowClock(true) }
        }
    }

    @Test
    fun holidayLogosTurnedOffAreCalledGrinchMode() {
        show(SettingsSection.Look, ui = Prefs.UiPrefs(holidayMarks = false))
        rule.onNode(hasText("Grinch mode. The sofa stays plain all year")).assertExists()
        rule.onNode(hasText("The sofa dresses up", substring = true)).assertDoesNotExist()
    }

    @Test
    fun holidayLogosAreOnUntilTheirRowTurnsThemOff() {
        show(SettingsSection.Look, ui = Prefs.UiPrefs(holidayMarks = true))
        rule.onNode(hasText("Grinch mode", substring = true)).assertDoesNotExist()
        try {
            press("Holiday logos")
            rule.waitUntil(5_000) { runBlocking { !prefs.all.first().holidayMarks } }
        } finally {
            runBlocking { prefs.setHolidayMarks(true) }
        }
    }

    @Test
    fun theHomePageNamesWhatOpensAtStart() {
        show(SettingsSection.Home, ui = Prefs.UiPrefs(startAction = "open:app:tv.kodi", startTitle = "Kodi", showStage = false))
        shows("Kodi")
    }

    @Test
    fun withoutTheStageNothingNewIsPinnedToIt() {
        fun menu(stageShown: Boolean) = menuItemsFor(
            tile = testTile("app:tv.netflix", title = "Netflix"),
            rowId = "apps",
            rowTitle = "Your apps",
            isPinned = false,
            canMoveLeft = false,
            canMoveRight = false,
            isStagePinned = false,
            onHide = {},
            onShow = {},
            onHideAllFrom = {},
            onHideRow = {},
            onPin = {},
            onUnpin = {},
            onMoveLeft = {},
            onMoveRight = {},
            onPinStage = {},
            onUnpinStage = {},
            onAppInfo = {},
            onUninstall = {},
            onPlay = {},
            onDismissNotice = {},
            onGuide = {},
            stageShown = stageShown,
        ).map { context.resources.getString(it.label) }
        assertTrue("Pin to the Stage" in menu(stageShown = true))
        assertFalse("Pin to the Stage" in menu(stageShown = false))
    }

    @Test
    fun largeTilesAreASizeUpWhereThereIsOne() {
        assertEquals(listOf(RowSize.M, RowSize.L, RowSize.L), listOf(RowSize.S, RowSize.M, RowSize.L).map { it.larger() })
    }

    @Test
    fun theInputsToStartWithLeaveOutTheRowsOwnControl() {
        val row = testRow("tvcontrols", testTile("input:hdmi1", title = "HDMI 1"), testTile("control:tv", title = "TV controls", action = "control:tv:open"), title = "Inputs")
        assertEquals(listOf("HDMI 1"), inputsOf(testSnapshot(rows = listOf(row))).map { it.title })
        assertEquals(emptyList<String>(), inputsOf(testSnapshot()).map { it.title })
    }
}
