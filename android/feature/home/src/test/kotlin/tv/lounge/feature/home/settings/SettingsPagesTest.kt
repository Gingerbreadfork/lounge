package tv.lounge.feature.home.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.core.RowSize
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LoungeVisuals
import tv.lounge.design.UiSound
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.R
import tv.lounge.feature.home.WITHIN_MS
import tv.lounge.feature.home.about.UpdateWord
import tv.lounge.feature.home.larger
import tv.lounge.feature.home.menuItemsFor
import tv.lounge.feature.home.screensaver.ShaderStyle
import tv.lounge.feature.home.screensaver.TvScreensaver
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testSnapshot
import tv.lounge.feature.home.testTile
import tv.lounge.feature.home.title
import tv.lounge.feature.home.tv.canStartWith
import tv.lounge.feature.home.tv.inputsOf
import tv.lounge.platform.Prefs
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus

/** Settings as a list of pages: what each holds, where focus lands on the way back, and what the newer switches do. */
@RunWith(RobolectricTestRunner::class)
class SettingsPagesTest {
    @get:Rule val rule = createComposeRule()

    private val context = ApplicationProvider.getApplicationContext<android.content.Context>()
    private val prefs = Prefs(context)
    private val opened = mutableListOf<SettingsSection>()
    private var liteOpened = 0
    private var ownThemesOpened = 0
    private val themesSet = mutableListOf<Prefs.Theme>()
    private var soundsOpened = 0
    private val recentSet = mutableListOf<Int>()
    private val backdropSet = mutableListOf<String>()

    private fun show(section: SettingsSection?, cameFrom: Overlay? = null, ui: Prefs.UiPrefs = Prefs.UiPrefs(), known: Boolean = true, power: PowerSetup? = null, theme: Prefs.Theme = Prefs.Theme.Dusk) {
        val first = FocusRequester()
        rule.setContent {
            LoungeTheme {
                CompositionLocalProvider(LocalRestarts provides Restarts(power) {}) {
                    Column {
                        QuickSettingsSheet(
                            prefs = prefs,
                            section = section,
                            onSection = { opened += it },
                            ui = ui,
                            theme = theme,
                            sounds = true,
                            lite = null,
                            reducedMotion = null,
                            showMobileApps = false,
                            isDefaultHome = true,
                            enabledChannels = 0.takeIf { known },
                            enabledPlugins = 2.takeIf { known },
                            diagnostics = { error("not asked for") },
                            onSetTheme = { themesSet += it },
                            onSounds = { soundsOpened++ },
                            onLite = { liteOpened++ },
                            onOwnThemes = { ownThemesOpened++ },
                            onSetReducedMotion = {},
                            onSetShowMobileApps = {},
                            onRequestPermission = {},
                            say = {},
                            onChannels = {},
                            onRows = {},
                            rowsSummary = "All shown",
                            onGroups = {},
                            groupsSummary = "None",
                            recentApps = 5.takeIf { known },
                            onSetRecentApps = { recentSet += it },
                            backdrop = "lounge:ink",
                            backdrops = emptyList<ShaderStyle>().takeIf { known },
                            onSetBackdrop = { backdropSet += it },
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
        }
        rule.runOnIdle { runCatching { first.requestFocus() } }
        rule.waitForIdle()
    }

    /** Presses OK on the row with this title. */
    private fun press(title: String) =
        rule.onNode(hasClickAction() and hasText(title)).performSemanticsAction(SemanticsActions.OnClick)

    private fun shows(vararg titles: String) = titles.forEach { rule.onNode(hasText(it)).assertExists() }

    /** The rows with these titles are all there, one under the other in this order. */
    private fun showsInOrder(vararg titles: String) {
        val tops = titles.map { rule.onNode(hasText(it)).fetchSemanticsNode().positionInRoot.y }
        assertEquals(titles.toList(), titles.zip(tops).sortedBy { it.second }.map { it.first })
    }

    @Test
    fun yourAppsSaysAndDoesNothingUntilItsNumberIsKnown() {
        show(SettingsSection.Home, known = false)
        rule.onNode(hasText("5 recent", substring = true)).assertDoesNotExist()
        press("Your apps")
        assertEquals(emptyList<Int>(), recentSet)
    }

    @Test
    fun yourAppsStepsOnFromItsNumber() {
        show(SettingsSection.Home)
        press("Your apps")
        assertEquals(listOf(10), recentSet)
    }

    @Test
    fun theBackgroundIsNotCalledStillBeforeTheScenesAreRead() {
        show(SettingsSection.Look, known = false)
        rule.onNode(hasText("Still")).assertDoesNotExist()
        press("Background")
        assertEquals(emptyList<String>(), backdropSet)
    }

    @Test
    fun settingsOpensOnAShortListOfPages() {
        show(null)
        showsInOrder("Home screen", "Kids mode", "Look", "Remote and sounds", "Plugins", "Notifications", "Phone companion", "Ask AI", "Access", "This TV", "About and updates", "What's new")
        // Each page says what is in it, and none of a page's rows is on the list.
        shows("Theme, background, sizes, the clock and the screensaver")
        rule.onNode(hasText("Theme")).assertDoesNotExist()
        rule.onNode(isFocused()).assert(hasText("Home screen"))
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
        rule.onNode(isFocused()).assert(hasText("Language"))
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
        rule.onNode(isFocused()).assert(hasText("This TV"))
    }

    @Test
    fun backFromASheetLandsOnTheRowThatOpenedIt() {
        show(SettingsSection.Look, cameFrom = Overlay.Ambient)
        rule.onNode(isFocused()).assert(hasText("Screensaver"))
    }

    @Test
    fun backFromPowerSetupOnThisTvLandsOnTheRowThatOpenedIt() {
        show(SettingsSection.ThisTv, cameFrom = Overlay.PowerSetup, power = PowerSetup(context))
        rule.onNode(isFocused()).assert(hasText("Restart this TV"))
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
        rule.onNode(isFocused()).assert(hasText("Lite mode"))
    }

    @Test
    fun yourThemesSaysHowManyThereAreAndOpensThem() {
        show(SettingsSection.Look)
        rule.onNode(hasText("Your themes")).assert(hasText("None yet"))
        press("Your themes")
        assertEquals(1, ownThemesOpened)
    }

    @Test
    fun backFromYourThemesLandsOnItsRow() {
        val sea = Prefs.OwnTheme("1", "Sea", "Cyan.Rich.Dark.Amber.Bright")
        show(SettingsSection.Look, cameFrom = Overlay.OwnThemes, ui = Prefs.UiPrefs(ownThemes = listOf(sea, sea.copy(id = "2", name = "Cave"))))
        rule.onNode(isFocused()).assert(hasText("Your themes")).assert(hasText("2 themes"))
    }

    @Test
    fun theThemeRowGoesOnFromTheBuiltInThemesToThePersonsOwn() {
        val sea = Prefs.OwnTheme("1", "Sea", "Cyan.Rich.Dark.Amber.Bright")
        runBlocking { prefs.addOwnTheme(sea) }
        try {
            // After the last built-in theme comes the first of the person's own.
            show(SettingsSection.Look, ui = Prefs.UiPrefs(ownThemes = listOf(sea)), theme = Prefs.Theme.HighContrast)
            rule.onNode(hasText("Theme")).assert(hasText("High contrast"))
            press("Theme")
            assertEquals(emptyList<Prefs.Theme>(), themesSet)
            rule.waitUntil(WITHIN_MS) { runBlocking { prefs.all.first().ownTheme } == sea }
        } finally {
            runBlocking {
                prefs.deleteOwnTheme(sea.id)
                prefs.setTheme(Prefs.Theme.Dusk)
            }
        }
    }

    @Test
    fun afterThePersonsOwnThemesTheThemeRowStartsAgain() {
        val sea = Prefs.OwnTheme("1", "Sea", "Cyan.Rich.Dark.Amber.Bright")
        show(SettingsSection.Look, ui = Prefs.UiPrefs(ownThemes = listOf(sea), ownTheme = sea), theme = Prefs.Theme.Opera)
        rule.onNode(hasText("Theme")).assert(hasText("Sea"))
        press("Theme")
        assertEquals(listOf(Prefs.Theme.Dusk), themesSet)
    }

    @Test
    fun soundsOpensASheetOfItsOwn() {
        show(SettingsSection.Remote)
        press("Sounds")
        assertEquals(1, soundsOpened)
    }

    @Test
    fun backFromTheSoundsSheetLandsOnItsRow() {
        show(SettingsSection.Remote, cameFrom = Overlay.Sounds)
        rule.onNode(isFocused()).assert(hasText("Sounds"))
    }

    private class SoundsChanged {
        val sounds = mutableListOf<Boolean?>()
        val volumes = mutableListOf<Prefs.SoundVolume>()
        val switches = mutableListOf<Pair<Prefs.Sound, Boolean>>()
    }

    private fun showSounds(ui: Prefs.UiPrefs, changed: SoundsChanged = SoundsChanged(), tvSounds: Boolean = true) {
        val first = FocusRequester()
        rule.setContent {
            LoungeTheme {
                Column {
                    SoundsSheet(
                        ui = ui,
                        onSetSounds = { changed.sounds += it },
                        onSetVolume = { changed.volumes += it },
                        onSetSound = { sound, on -> changed.switches += sound to on },
                        firstFocus = first,
                        tvSounds = tvSounds,
                    )
                }
            }
        }
        rule.runOnIdle { runCatching { first.requestFocus() } }
        rule.waitForIdle()
    }

    @Test
    fun theSoundsSheetHasSoundsItsVolumeThenASwitchForEachSound() {
        val changed = SoundsChanged()
        showSounds(Prefs.UiPrefs(soundsOff = setOf(Prefs.Sound.Opening)), changed)
        // The test's screen ends before the chime's label, so only the rows above it are put in order.
        showsInOrder("Volume", "Which sounds play", "Moving", "Opening", "Going back")
        shows("Pop-ups from your home", "Chime", "With a pop-up, such as a ring at the door, if your home asks for one. Heard over whatever is playing, even with Sounds off.")
        shows("Full", "When OK opens something", "When Back closes something")
        rule.onNode(isFocused()).assert(hasText("Sounds"))
        rule.onNode(hasText("Sounds is off, so moving, opening and going back make no sound.")).assertDoesNotExist()
        press("Volume")
        press("Opening")
        press("Going back")
        press("Sounds")
        // OK steps the volume round from Full to Quiet, like the other values.
        assertEquals(listOf(Prefs.SoundVolume.Quiet), changed.volumes)
        assertEquals(listOf(Prefs.Sound.Opening to true, Prefs.Sound.GoingBack to false), changed.switches)
        assertEquals(listOf(false), changed.sounds)
    }

    @Test
    fun withSoundsOffTheRestCanStillBeSetAndTheSheetSaysWhenTheyApply() {
        val changed = SoundsChanged()
        showSounds(Prefs.UiPrefs(sounds = false, soundsVolume = Prefs.SoundVolume.Medium), changed)
        shows("Sounds is off, so moving, opening and going back make no sound.", "Medium")
        press("Volume")
        press("Moving")
        assertEquals(listOf(Prefs.SoundVolume.Full), changed.volumes)
        assertEquals(listOf(Prefs.Sound.Moving to false), changed.switches)
    }

    @Test
    fun soundsStepsThroughOnOffAndTheSameAsTheTvAndSaysWhyNothingPlays() {
        val changed = SoundsChanged()
        showSounds(Prefs.UiPrefs(sounds = null), changed, tvSounds = false)
        shows("Same as the TV", "System sounds are off in the TV's settings, so moving, opening and going back make no sound. Turn them on there, or set Sounds to On.")
        rule.onNode(hasText("Sounds is off, so moving, opening and going back make no sound.")).assertDoesNotExist()
        press("Sounds")
        assertEquals(listOf<Boolean?>(true), changed.sounds)
        assertEquals(listOf(null, true, false), listOf<Boolean?>(false, null, true).map { it.stepTri(1) })
    }

    @Test
    fun theSameAsTheTvSaysNothingWhileTheTvsSoundsAreOn() {
        showSounds(Prefs.UiPrefs(sounds = null), tvSounds = true)
        shows("Same as the TV")
        rule.onNode(hasText("make no sound", substring = true)).assertDoesNotExist()
    }

    @Test
    fun aChangeOnTheSoundsSheetIsHeardAsItWillSound() {
        val untouched = Prefs.UiPrefs()
        fun heard(after: Prefs.UiPrefs, before: Prefs.UiPrefs = untouched, tvSounds: Boolean = true) = soundForChange(before, after, tvSounds)?.let { (sound, choice) -> sound to choice.gain }
        // A new volume plays the opening sound at the new level, or another still on.
        assertEquals(UiSound.Open to Prefs.SoundVolume.Quiet.gain, heard(untouched.copy(soundsVolume = Prefs.SoundVolume.Quiet)))
        val noOpening = untouched.copy(soundsOff = setOf(Prefs.Sound.Opening))
        assertEquals(UiSound.Tick to Prefs.SoundVolume.Medium.gain, heard(noOpening.copy(soundsVolume = Prefs.SoundVolume.Medium), noOpening))
        // A sound switched on plays itself; one switched off plays nothing.
        assertEquals(UiSound.Open to 1f, heard(untouched, noOpening))
        assertNull(heard(noOpening))
        // Turning Sounds on plays the sample; turning it off, or anything while it is off, plays nothing.
        val off = untouched.copy(sounds = false)
        assertEquals(UiSound.Open to 1f, heard(untouched, off))
        assertNull(heard(off))
        assertNull(heard(off.copy(soundsVolume = Prefs.SoundVolume.Quiet), off))
        assertNull(heard(off, off.copy(soundsOff = setOf(Prefs.Sound.Opening))))
        // The same as the TV plays as the TV's own system sounds do.
        val same = untouched.copy(sounds = null)
        assertEquals(UiSound.Open to 1f, heard(same, off, tvSounds = true))
        assertNull(heard(same, off, tvSounds = false))
        assertNull(heard(same.copy(soundsVolume = Prefs.SoundVolume.Quiet), same, tvSounds = false))
        assertEquals(UiSound.Open to 1f, heard(untouched, same, tvSounds = false))
        // Pop-ups switched on plays the chime, and a new volume is never heard through it.
        val noChime = untouched.copy(soundsOff = setOf(Prefs.Sound.PopUps))
        assertEquals(UiSound.Chime to 1f, heard(untouched, noChime))
        // As a real chime would, it plays with Sounds off or the TV's sounds off, at the volume set.
        val offNoChime = noChime.copy(sounds = false, soundsVolume = Prefs.SoundVolume.Quiet)
        assertEquals(UiSound.Chime to Prefs.SoundVolume.Quiet.gain, heard(offNoChime.copy(soundsOff = emptySet()), offNoChime))
        val sameNoChime = noChime.copy(sounds = null)
        assertEquals(UiSound.Chime to 1f, heard(sameNoChime.copy(soundsOff = emptySet()), sameNoChime, tvSounds = false))
        val onlyChime = untouched.copy(soundsOff = setOf(Prefs.Sound.Moving, Prefs.Sound.Opening, Prefs.Sound.GoingBack))
        assertNull(heard(onlyChime.copy(soundsVolume = Prefs.SoundVolume.Quiet), onlyChime))
        // With every sound switched off a new volume has nothing to play.
        val none = untouched.copy(soundsOff = Prefs.Sound.entries.toSet())
        assertNull(heard(none.copy(soundsVolume = Prefs.SoundVolume.Quiet), none))
    }

    @Test
    fun theSoundsPlayAsTheyAreSet() {
        val untouched = Prefs.UiPrefs().soundChoice()
        assertEquals(tv.lounge.design.SoundChoice(), untouched)
        val set = Prefs.UiPrefs(sounds = true, soundsVolume = Prefs.SoundVolume.Quiet, soundsOff = setOf(Prefs.Sound.Moving, Prefs.Sound.GoingBack)).soundChoice()
        assertEquals(tv.lounge.design.SoundChoice(on = true, gain = Prefs.SoundVolume.Quiet.gain, off = setOf(tv.lounge.design.UiSound.Tick, tv.lounge.design.UiSound.Close)), set)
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
        showsInOrder("Automatic", "Left out in Lite mode", "Moving light and live backgrounds", "Light behind the focused tile", "Fades", "Screensaver movement", "Now playing bars", "Rows ready ahead")
        shows("On for this TV now, so it stays quick")
        rule.onNode(hasText("Lite mode is off, so all of these show. They apply while it is on.")).assertDoesNotExist()
        press("Fades")
        press("Now playing bars")
        assertEquals(listOf(Prefs.LiteKeep.Fades to false, Prefs.LiteKeep.NowPlayingBars to true), keeps)
    }

    @Test
    fun theLiteSheetSaysWhenItsSwitchesChangeNothingAndWhatThisTvCannotDo() {
        val keeps = mutableListOf<Pair<Prefs.LiteKeep, Boolean>>()
        showLite(lite = false, kept = emptySet(), visuals = LoungeVisuals.TierB, movingLight = false, keeps = keeps)
        shows("Lite mode is off, so all of these show. They apply while it is on.", "Needs Android 13 or later, which this TV does not have. 2D scenes keep moving.")
        press("Moving light and live backgrounds")
        assertEquals(emptyList<Pair<Prefs.LiteKeep, Boolean>>(), keeps)
    }

    @Test
    fun aSwitchIsSavedWhenItsRowIsPressed() {
        show(SettingsSection.Look, ui = Prefs.UiPrefs(showClock = true))
        try {
            press("Clock")
            rule.waitUntil(WITHIN_MS) { runBlocking { !prefs.all.first().showClock } }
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
            rule.waitUntil(WITHIN_MS) { runBlocking { !prefs.all.first().holidayMarks } }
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
