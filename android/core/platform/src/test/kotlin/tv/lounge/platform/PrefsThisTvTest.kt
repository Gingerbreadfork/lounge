package tv.lounge.platform

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** What is so of one TV stays on it: through an update from an older Lounge, and not by way of Android's backup. */
@RunWith(RobolectricTestRunner::class)
class PrefsThisTvTest {
    private val context = RuntimeEnvironment.getApplication()
    private val dir = File(context.cacheDir, "stores").apply { deleteRecursively(); mkdirs() }
    private val backedUp = File(dir, "lounge.preferences_pb")
    private val thisTv = File(dir, "this_tv.preferences_pb")
    private val button = RemoteButton(RemoteKey(183, 0), "open:app:tv.kodi", "Kodi")

    /** A store that can lose the power as it is about to save. */
    private class Cut(private val under: DataStore<Preferences>, var cut: Boolean = false) : DataStore<Preferences> by under {
        override suspend fun updateData(transform: suspend (t: Preferences) -> Preferences): Preferences =
            if (cut) throw IOException("the power went") else under.updateData(transform)
    }

    private class Run(val prefs: Prefs, val shared: Cut, val tv: Cut)

    /** One run of Lounge on the files as they are, ended before the next can begin. */
    private fun run(updated: Boolean, block: suspend (Run) -> Unit) = runBlocking {
        val scope = CoroutineScope(Dispatchers.IO + Job())
        val shared = Cut(PreferenceDataStoreFactory.create(scope = scope) { backedUp })
        val tv = Cut(PreferenceDataStoreFactory.create(scope = scope) { thisTv })
        try {
            block(Run(Prefs(context, shared, tv) { updated }, shared, tv))
        } finally {
            scope.coroutineContext.job.cancelAndJoin()
        }
    }

    private fun write(file: File, change: (MutablePreferences) -> Unit) = runBlocking {
        val scope = CoroutineScope(Dispatchers.IO + Job())
        PreferenceDataStoreFactory.create(scope = scope) { file }.edit { change(it) }
        scope.coroutineContext.job.cancelAndJoin()
    }

    /** The one file an older Lounge kept, written as the released versions write it. */
    private fun olderLounge() = write(backedUp) {
        it[stringPreferencesKey("theme")] = "Opera"
        it[stringPreferencesKey("language")] = "de"
        it[booleanPreferencesKey("notifications")] = true
        it[booleanPreferencesKey("large_tiles")] = true
        it[booleanPreferencesKey("onboarding_done")] = true
        it[intPreferencesKey("onboarding_step")] = 4
        it[booleanPreferencesKey("companion_enabled")] = true
        it[stringPreferencesKey("previous_screensaver")] = "tv.maker/.Dream"
        it[stringPreferencesKey("previous_screensaver_enabled")] = "1"
        it[longPreferencesKey("bundled_plugins_stamp")] = 7L
        it[longPreferencesKey("notifications_seen_at")] = 9L
        it[stringPreferencesKey("start_action")] = "open:app:tv.kodi"
        it[stringPreferencesKey("start_title")] = "Kodi"
        it[stringPreferencesKey("remote_buttons")] = RemoteButtons.encode(listOf(button))
        it[booleanPreferencesKey("remote_buttons_expected")] = true
        it[booleanPreferencesKey("ask_switches")] = true
        it[booleanPreferencesKey("ask_tv")] = true
        it[booleanPreferencesKey("kids_held")] = true
        it[stringSetPreferencesKey("kids_held_apps")] = setOf("tv.a", "tv.b")
    }

    private suspend fun assertLook(prefs: Prefs) = prefs.all.first().let {
        assertEquals(listOf(Prefs.Theme.Opera, "de", true, true), listOf(it.theme, it.language, it.largeTiles, it.notifications))
    }

    /** That everything the older Lounge knew of this TV is still known. */
    private suspend fun assertKept(prefs: Prefs) {
        val ui = prefs.all.first()
        assertTrue(ui.loaded && ui.onboardingDone && ui.companionEnabled && ui.remoteButtonsExpected && ui.askSwitches && ui.askTv)
        assertEquals(4, ui.onboardingStep)
        assertEquals("open:app:tv.kodi" to "Kodi", ui.startAction to ui.startTitle)
        assertEquals(listOf(button), ui.remoteButtons)
        assertEquals(true to setOf("tv.a", "tv.b"), ui.kidsHeld to ui.kidsHeldApps)
        assertTrue(prefs.onboardingDone.first() && prefs.companionEnabled.first())
        assertEquals(listOf(button), prefs.remoteButtons.first())
        assertEquals("tv.maker/.Dream" to "1", prefs.previousScreensaver.first() to prefs.previousScreensaverEnabled.first())
        assertEquals(7L, prefs.bundledPluginsStamp.first())
        assertEquals(9L, prefs.notifications.first().seenAt)
    }

    /** That nothing is known of this TV, as before setup. */
    private suspend fun assertNothingKnown(prefs: Prefs) {
        val ui = prefs.all.first()
        assertTrue(ui.loaded)
        assertFalse(ui.onboardingDone || ui.companionEnabled || ui.remoteButtonsExpected || ui.askSwitches || ui.askTv)
        assertEquals(0, ui.onboardingStep)
        assertNull(ui.startAction)
        assertEquals(emptyList<RemoteButton>(), ui.remoteButtons)
        assertEquals(null to emptySet<String>(), ui.kidsHeld to ui.kidsHeldApps)
        assertFalse(prefs.onboardingDone.first() || prefs.companionEnabled.first())
        assertNull(prefs.previousScreensaver.first() ?: prefs.previousScreensaverEnabled.first())
        assertEquals(0L, prefs.bundledPluginsStamp.first())
        assertEquals(0L, prefs.notifications.first().seenAt)
    }

    private suspend fun namesIn(store: DataStore<Preferences>) = store.data.first().asMap().keys.map { it.name }.toSet()

    @Test
    fun an_update_in_place_keeps_everything_and_takes_it_out_of_the_backup() {
        olderLounge()
        run(updated = true) {
            assertKept(it.prefs)
            // The first frame shows the look, and does not claim to know whether setup is done.
            val first = it.prefs.firstFrame.first()
            assertEquals(Prefs.Theme.Opera to false, first.theme to first.loaded)
            it.prefs.moveThisTvState()
            assertKept(it.prefs)
            assertLook(it.prefs)
            assertEquals(setOf("theme", "language", "notifications", "large_tiles"), namesIn(it.shared))
        }
        run(updated = true) {
            it.prefs.moveThisTvState()
            assertKept(it.prefs)
            assertLook(it.prefs)
        }
    }

    @Test
    fun the_power_going_in_the_middle_of_the_move_loses_nothing() {
        olderLounge()
        // Before anything is saved.
        run(updated = true) {
            it.tv.cut = true
            it.prefs.moveThisTvState()
            assertKept(it.prefs)
        }
        // With the new copies saved and the old ones still there.
        run(updated = true) {
            it.shared.cut = true
            it.prefs.moveThisTvState()
            assertKept(it.prefs)
            it.prefs.setCompanionEnabled(false)
            it.prefs.clearRemoteButton(button.key)
        }
        // What was chosen since stands, and the old copies are nothing to go by.
        run(updated = true) {
            assertTrue("companion_enabled" in namesIn(it.shared))
            for (moved in listOf(false, true)) {
                if (moved) it.prefs.moveThisTvState()
                val ui = it.prefs.all.first()
                assertTrue(ui.onboardingDone && !ui.companionEnabled && ui.remoteButtons.isEmpty() && ui.kidsHeld == true)
            }
            assertFalse("companion_enabled" in namesIn(it.shared))
        }
    }

    @Test
    fun a_choice_made_before_the_move_stands_and_loses_nothing_else() {
        olderLounge()
        run(updated = true) {
            assertTrue(it.prefs.addKidsHeld(listOf("tv.c")))
            it.prefs.clearRemoteButton(button.key)
            it.prefs.setPreviousScreensaver(null)
            it.prefs.moveThisTvState()
            val ui = it.prefs.all.first()
            assertEquals(setOf("tv.a", "tv.b", "tv.c"), ui.kidsHeldApps)
            assertEquals(emptyList<RemoteButton>(), ui.remoteButtons)
            assertNull(it.prefs.previousScreensaver.first())
            assertTrue(ui.onboardingDone && ui.companionEnabled)
        }
    }

    @Test
    fun a_new_tv_given_an_older_lounges_backup_starts_with_its_look_alone() {
        olderLounge()
        run(updated = false) {
            // From the first read on, before anything is moved.
            assertNothingKnown(it.prefs)
            assertLook(it.prefs)
            it.prefs.moveThisTvState()
            assertNothingKnown(it.prefs)
            assertLook(it.prefs)
            assertEquals(setOf("theme", "language", "notifications", "large_tiles"), namesIn(it.shared))
            it.prefs.finishSetup()
        }
        // Updated in place later, it knows itself, and a backup put back over the file changes nothing of that.
        olderLounge()
        run(updated = true) {
            assertTrue(it.prefs.onboardingDone.first())
            assertFalse(it.prefs.companionEnabled.first())
            it.prefs.moveThisTvState()
            assertNull(it.prefs.all.first().kidsHeld)
            assertFalse("kids_held" in namesIn(it.shared))
        }
    }

    @Test
    fun a_tv_an_older_lounge_ran_on_is_known_whatever_android_says_of_the_install() {
        olderLounge()
        write(thisTv) { it[booleanPreferencesKey("moved")] = true }
        run(updated = false) {
            val ui = it.prefs.all.first()
            assertTrue(ui.onboardingDone && ui.companionEnabled && ui.kidsHeld == true)
            // That Lounge had passed this one over, so it was another TV's.
            assertFalse(ui.remoteButtonsExpected)
        }
    }

    @Test
    fun a_tv_that_cannot_save_says_so_and_goes_on_knowing_itself() {
        olderLounge()
        run(updated = true) {
            var told = 0
            val hearing = CoroutineScope(Dispatchers.Unconfined).launch(start = CoroutineStart.UNDISPATCHED) { Prefs.unsaved.collect { told++ } }
            it.tv.cut = true
            it.prefs.setCompanionEnabled(false)
            yield()
            assertEquals(1, told)
            // Kids mode holds nothing it could not put on record.
            assertFalse(it.prefs.setKidsHeld(false))
            assertFalse(it.prefs.addKidsHeld(listOf("tv.c")))
            assertEquals(1, told)
            assertKept(it.prefs)
            hearing.cancelAndJoin()
        }
    }

    /** A setting added later has to be put on one side or the other here. */
    @Test
    fun the_file_android_backs_up_holds_the_look_and_what_the_person_has_learned() = run(updated = true) {
        val prefs = it.prefs
        prefs.setNotifications(true)
        prefs.setOnboardingStep(3)
        prefs.finishSetup()
        prefs.setOnboardingDone(true)
        prefs.setNotificationsHidden("tv.a", true)
        prefs.setNotificationsSeenAt(5)
        prefs.setAmbientStyle("silk")
        prefs.setBackdrop("silk")
        prefs.setAllAppsSort(Prefs.SORT_OPENED)
        prefs.setPreviousScreensaver("tv.maker/.Dream")
        prefs.setPreviousScreensaverEnabled("1")
        prefs.useHoldHint()
        prefs.setShowStage(false)
        prefs.setShowTvControls(false)
        prefs.setShowClock(false)
        prefs.setHolidayMarks(false)
        prefs.setHoldTime(Prefs.HoldTime.Long)
        prefs.setTextSize(Prefs.TextSize.Large)
        prefs.setLargeTiles(true)
        prefs.setStartWith("open:app:tv.kodi", "Kodi")
        prefs.setRemoteButton(button)
        prefs.setRemoteButtonsExpected(true)
        prefs.setHomeButton(true)
        prefs.setHomeButtonSeen()
        prefs.setAskSwitches(true)
        prefs.setAskTv(true)
        prefs.setAskAloud(true)
        prefs.useAskExample()
        prefs.setKidsHeld(true)
        prefs.addKidsHeld(listOf("tv.a"))
        prefs.setNotesSeen("1.0.0")
        prefs.setCompanionEnabled(true)
        prefs.setBundledPluginsStamp(5)
        prefs.setShowMobileApps(true)
        prefs.setTheme(Prefs.Theme.Opera)
        prefs.addOwnTheme(Prefs.OwnTheme("1", "Sea", "Cyan.Rich.Dark.Amber.Bright"), use = true)
        prefs.setLanguage("de")
        prefs.setSounds(null)
        prefs.setSoundsVolume(Prefs.SoundVolume.Quiet)
        Prefs.Sound.entries.forEach { sound -> prefs.setSound(sound, false) }
        prefs.setLiteMode(true)
        Prefs.LiteKeep.entries.forEach { keep -> prefs.setLiteKeep(keep, true) }
        prefs.setReducedMotion(true)
        assertEquals(
            setOf(
                "theme", "own_themes", "own_theme", "language", "sounds_follow_tv", "sounds_volume", "lite_mode", "reduced_motion", "show_mobile_apps", "ambient_style", "backdrop", "all_apps_sort",
                "notifications", "notifications_hidden", "hold_hints_left", "show_stage", "show_tv_controls", "show_clock", "holiday_marks", "hold_time", "text_size", "large_tiles",
                "ask_aloud", "ask_examples_left", "notes_seen",
            ) + Prefs.Sound.entries.map { sound -> sound.key } + Prefs.LiteKeep.entries.map { keep -> keep.key },
            namesIn(it.shared),
        )
    }
}
