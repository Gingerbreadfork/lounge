package tv.lounge.platform

import androidx.datastore.preferences.core.edit
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** The settings a backup carries, and what a restore will and will not take from one. */
@RunWith(RobolectricTestRunner::class)
class PrefsBackupTest {
    @Test
    fun a_backup_names_how_the_home_looks_and_a_restore_sets_it_again() = runBlocking {
        val prefs = Prefs(RuntimeEnvironment.getApplication())
        val platform = AndroidPlatform(RuntimeEnvironment.getApplication())

        // A TV nobody has changed says each setting's default, with the two it follows the TV on.
        assertEquals(
            mapOf(
                "theme" to "Dusk", "own_themes" to "", "sounds" to "true", "lite_mode" to "auto", "reduced_motion" to "auto",
                "sounds_volume" to "Full", "sounds_moving" to "true", "sounds_opening" to "true", "sounds_going_back" to "true", "sounds_pop_ups" to "true",
                "lite_keeps_moving_light" to "false", "lite_keeps_tile_light" to "false", "lite_keeps_fades" to "false",
                "lite_keeps_screensaver_motion" to "false", "lite_keeps_now_playing_bars" to "false", "lite_keeps_every_row" to "false",
                "show_mobile_apps" to "false", "hold_hints" to "true", "show_stage" to "true", "show_clock" to "true",
                "show_tv_controls" to "true", "holiday_marks" to "true",
                "hold_time" to "Normal", "text_size" to "Normal", "large_tiles" to "false", "backdrop" to "still", "ambient_style" to "pictures", "all_apps_sort" to "az",
                "notifications" to "true", "notifications_hidden" to "",
            ),
            platform.preferences(),
        )
        // A backup from before the sounds had a volume and switches leaves them playing as they did.
        platform.restorePreferences(mapOf("theme" to "Dusk", "sounds" to "true"))
        assertEquals(Prefs.SoundVolume.Full to emptySet<Prefs.Sound>(), prefs.all.first().let { it.soundsVolume to it.soundsOff })

        // A TV in setup has nothing to settle. One that finished setup on an older Lounge, with
        // notification access already given, has them off from then on and is told once.
        assertEquals(false, prefs.settleNotifications(accessGiven = true))
        prefs.setOnboardingDone(true)
        assertEquals(false, prefs.notifications.first().shown)
        assertEquals(true, prefs.settleNotifications(accessGiven = true))
        assertEquals(false, prefs.settleNotifications(accessGiven = true))
        assertEquals("false", platform.preferences()["notifications"])
        // Finishing setup again leaves a choice already made alone.
        prefs.finishSetup()
        assertEquals(false, prefs.notifications.first().shown)
        prefs.setCompanionEnabled(true)
        val backup = mapOf(
            "theme" to "Opera", "own_themes" to "", "sounds" to "false", "lite_mode" to "true", "reduced_motion" to "false",
            "sounds_volume" to "Quiet", "sounds_moving" to "true", "sounds_opening" to "false", "sounds_going_back" to "true", "sounds_pop_ups" to "false",
            "lite_keeps_moving_light" to "false", "lite_keeps_tile_light" to "true", "lite_keeps_fades" to "false",
            "lite_keeps_screensaver_motion" to "false", "lite_keeps_now_playing_bars" to "true", "lite_keeps_every_row" to "false",
            "show_mobile_apps" to "true", "hold_hints" to "false", "show_stage" to "false", "show_clock" to "false", "show_tv_controls" to "false", "holiday_marks" to "false",
            "hold_time" to "Long", "text_size" to "Largest", "large_tiles" to "true", "backdrop" to "silk", "ambient_style" to "plugin:tv.example.scenes:smoke", "all_apps_sort" to "opened",
            "notifications" to "false", "notifications_hidden" to "android,tv.example.shop",
        )
        // What belongs to this TV alone is not a backup's to change, whatever the file says.
        platform.restorePreferences(backup + mapOf("onboarding_done" to "false", "companion_enabled" to "false", "made_up" to "x"))
        val restored = prefs.all.first()
        assertEquals(Prefs.Theme.Opera, restored.theme)
        assertEquals(false, restored.sounds)
        assertEquals(Prefs.SoundVolume.Quiet to setOf(Prefs.Sound.Opening, Prefs.Sound.PopUps), restored.soundsVolume to restored.soundsOff)
        assertEquals(true, restored.liteMode)
        assertEquals(setOf(Prefs.LiteKeep.TileLight, Prefs.LiteKeep.NowPlayingBars), restored.liteKeeps)
        assertEquals(false, restored.reducedMotion)
        assertEquals(true, restored.showMobileApps)
        assertEquals(listOf(false, false, false, true), listOf(restored.showStage, restored.showClock, restored.showTvControls, restored.largeTiles))
        assertEquals(Prefs.HoldTime.Long to Prefs.TextSize.Largest, restored.holdTime to restored.textSize)
        assertEquals("silk", restored.backdrop)
        assertEquals(Prefs.SORT_OPENED, restored.allAppsSort)
        assertEquals("plugin:tv.example.scenes:smoke", prefs.ambientStyle.first())
        assertEquals(Prefs.NotificationPrefs(shown = false, hiddenApps = setOf("android", "tv.example.shop")), prefs.notifications.first())
        assertTrue(restored.onboardingDone && restored.companionEnabled)
        assertEquals(backup, platform.preferences())

        // A value that is not one of a setting's own is passed over, and so is a setting left out.
        platform.restorePreferences(mapOf("theme" to "Neon", "sounds" to "loud", "lite_mode" to "sometimes", "backdrop" to " ", "all_apps_sort" to "size", "notifications_hidden" to "tv.a, not a package", "hold_time" to "Forever", "text_size" to "Huge", "show_stage" to "maybe", "lite_keeps_fades" to "yes", "sounds_volume" to "Loud", "sounds_moving" to "off"))
        assertEquals(backup, platform.preferences())

        // Following the TV again is a value like any other.
        platform.restorePreferences(mapOf("lite_mode" to "auto", "reduced_motion" to "auto", "sounds" to "auto"))
        assertNull(prefs.all.first().liteMode)
        assertNull(prefs.all.first().reducedMotion)
        assertNull(prefs.all.first().sounds)
        assertEquals("auto", platform.preferences()["sounds"])
        // A backup from before the sounds could follow the TV still turns them on or off.
        platform.restorePreferences(mapOf("sounds" to "true"))
        assertEquals(true, prefs.all.first().sounds)
        prefs.setSounds(null)
        prefs.setSounds(false)
        assertEquals("false", platform.preferences()["sounds"])
        assertEquals("Opera", platform.preferences()["theme"])
    }

    @Test
    fun a_file_from_a_lounge_before_same_as_the_tv_reads_as_it_did() = runBlocking {
        // Written as the released versions write it: the sounds' switch alone, as a boolean.
        val file = java.io.File(RuntimeEnvironment.getApplication().cacheDir, "released.preferences_pb").apply { delete() }
        val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.IO + kotlinx.coroutines.SupervisorJob())
        val released = androidx.datastore.preferences.core.PreferenceDataStoreFactory.create(scope = scope) { file }
        released.edit { it[androidx.datastore.preferences.core.booleanPreferencesKey("sounds")] = false }
        val read = released.data.first()
        assertEquals(false, Prefs.soundsIn(read))
        released.edit { it[androidx.datastore.preferences.core.booleanPreferencesKey("sounds")] = true }
        assertEquals(true, Prefs.soundsIn(released.data.first()))
        assertEquals(true, Prefs.soundsIn(androidx.datastore.preferences.core.emptyPreferences()))
        scope.cancel()
    }

    @Test
    fun what_lounge_holds_on_this_tv_stays_on_this_tv() = runBlocking {
        val app = RuntimeEnvironment.getApplication()
        val prefs = Prefs(app)
        val platform = AndroidPlatform(app)
        prefs.setHomeButton(true)
        prefs.setHomeButtonSeen()
        prefs.setRemoteButtonsExpected(true)
        prefs.noteHolds(isHome = true, powerReady = true)
        prefs.noteHomesOff(setOf("com.google.android.apps.tv.launcherx"), emptySet())
        prefs.setRestarting("tv.lounge.launcher/tv.lounge.launcher.RemoteButtonService")
        val kept = prefs.all.first()
        assertTrue(kept.homeButton && kept.homeButtonSeen && kept.remoteButtonsExpected)
        // The first frame is drawn from the shared file alone and never waits on this one.
        assertEquals(false, prefs.firstFrame.first().homeButton)
        assertEquals(HoldsExpected(home = true, homesOff = setOf("com.google.android.apps.tv.launcherx"), buttons = true, power = true), prefs.holdsExpected.first())

        // Not in what the phone backs up, and not set by a restore that names them.
        val exported = platform.preferences()
        for (name in listOf("home_button", "home_button_seen", "home_button_seen_on", "home_expected", "homes_off_expected", "home_given_back", "power_expected", "remote_buttons_expected", "restarting", "lost_key", "lost_round")) {
            assertTrue(name, name !in exported)
        }
        prefs.setHomeButton(false)
        platform.restorePreferences(mapOf("home_button" to "true", "home_expected" to "false"))
        assertEquals(false, prefs.all.first().homeButton)
        assertEquals(true, prefs.holdsExpected.first().home)

        // Not in the one file Android backs up, which backup_rules.xml names, but where Android backs up nothing.
        val backedUp = java.io.File(app.filesDir, "datastore/lounge.preferences_pb").takeIf { it.exists() }?.readBytes()?.toString(Charsets.ISO_8859_1).orEmpty()
        assertTrue(listOf("home_button", "home_expected", "homes_off_expected", "home_given_back", "power_expected", "remote_buttons_expected", "restarting").none { backedUp.contains(it) })
        assertTrue(java.io.File(app.noBackupFilesDir, "this_tv.preferences_pb").readBytes().toString(Charsets.ISO_8859_1).contains("home_expected"))
    }

    @Test
    fun the_home_given_back_and_taken_again_is_noted_again() = runBlocking {
        val prefs = Prefs(RuntimeEnvironment.getApplication())
        prefs.noteHolds(isHome = true, powerReady = false)
        prefs.noteHomesOff(emptySet(), setOf("com.google.android.apps.tv.launcherx"))
        assertEquals(false, prefs.noteHolds(isHome = true, powerReady = false).home)
        prefs.noteHomeTaken()
        assertEquals(true, prefs.noteHolds(isHome = true, powerReady = false).home)
        assertEquals(false, prefs.holdsExpected.first().givenBack)
    }
}
