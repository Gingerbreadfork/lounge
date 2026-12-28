package tv.lounge.platform

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** A remote button given a new job is taken whole, and every other key goes on as it was. */
class RemoteButtonsTest {
    private val netflix = RemoteKey(KeyEvent.KEYCODE_BUTTON_3, 258)
    private val jellyfin = RemoteButton(netflix, "open:app:org.jellyfin.androidtv", "Jellyfin")

    @Test
    fun a_press_is_taken_from_down_to_up() {
        val presses = ButtonPresses()
        val wanted = { key: RemoteKey -> key == netflix }
        assertEquals(Press.Pressed(netflix), presses.onKey(netflix, down = true, downTime = 10, wanted = wanted))
        // A remote that repeats by itself sends the same press down again.
        assertEquals(Press.Taken, presses.onKey(netflix, down = true, downTime = 10, wanted = wanted))
        assertEquals(Press.Released(netflix), presses.onKey(netflix, down = false, downTime = 10, wanted = wanted))
        // The next press is a new one.
        assertEquals(Press.Pressed(netflix), presses.onKey(netflix, down = true, downTime = 900, wanted = wanted))
        assertEquals(Press.Released(netflix), presses.onKey(netflix, down = false, downTime = 900, wanted = wanted))
    }

    @Test
    fun a_key_nobody_wants_goes_on_whole() {
        val presses = ButtonPresses()
        val red = RemoteKey(KeyEvent.KEYCODE_PROG_RED, 398)
        assertEquals(Press.Passed, presses.onKey(red, down = true, downTime = 10) { false })
        assertEquals(Press.Passed, presses.onKey(red, down = false, downTime = 10) { false })
        // A release with no press before it, as when the service starts with a key held.
        assertEquals(Press.Passed, presses.onKey(netflix, down = false, downTime = 5) { true })
    }

    @Test
    fun a_press_that_never_came_up_does_not_swallow_the_next() {
        val presses = ButtonPresses()
        assertEquals(Press.Pressed(netflix), presses.onKey(netflix, down = true, downTime = 10) { true })
        assertEquals(Press.Pressed(netflix), presses.onKey(netflix, down = true, downTime = 700) { true })
        // Its job taken away while it is held, the press under way is still taken to its end.
        assertEquals(Press.Released(netflix), presses.onKey(netflix, down = false, downTime = 700) { false })
        assertEquals(Press.Passed, presses.onKey(netflix, down = true, downTime = 1_500) { false })
    }

    @Test
    fun a_press_answered_too_late_is_left_to_the_app_that_already_has_it() {
        val presses = ButtonPresses()
        assertEquals(Press.Passed, presses.onKey(netflix, down = true, downTime = 10, late = true) { true })
        assertEquals(Press.Passed, presses.onKey(netflix, down = false, downTime = 10, late = true) { true })
        // The release of a press that was taken in time is taken however late it is answered.
        assertEquals(Press.Pressed(netflix), presses.onKey(netflix, down = true, downTime = 900) { true })
        assertEquals(Press.Released(netflix), presses.onKey(netflix, down = false, downTime = 900, late = true) { true })
    }

    @Test
    fun the_screensavers_button_starts_it_and_ends_it() {
        fun now(awake: Boolean = true, ours: Boolean = false, showing: Boolean = false, canEnd: Boolean = false) = ScreensaverButton.now(awake, ours, showing, canEnd)
        assertEquals(ScreensaverButton.Start, now())
        assertEquals(ScreensaverButton.End, now(ours = true))
        assertEquals(ScreensaverButton.End, now(showing = true, canEnd = true))
        // One that Lounge cannot end is ended by the press going on to it.
        assertEquals(ScreensaverButton.OwnJob, now(showing = true))
        // A TV that is off is left to the button's own job, as with every other.
        assertEquals(ScreensaverButton.OwnJob, now(awake = false, canEnd = true))
    }

    @Test
    fun the_keys_that_work_the_tv_are_never_taken() {
        val presses = ButtonPresses()
        val fixed = listOf(
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_CENTER,
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_HOME, KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN,
            KeyEvent.KEYCODE_VOLUME_MUTE, KeyEvent.KEYCODE_POWER, KeyEvent.KEYCODE_TV_POWER, KeyEvent.KEYCODE_SLEEP, KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_BUTTON_B,
        )
        for (code in fixed) {
            val key = RemoteKey(code, 100)
            assertTrue("$code", key.fixed)
            assertEquals("$code", Press.Passed, presses.onKey(key, down = true, downTime = 10) { true })
            assertEquals("$code", Press.Passed, presses.onKey(key, down = false, downTime = 10) { true })
        }
        // A key that says nothing of itself cannot be told from any other.
        assertTrue(RemoteKey(KeyEvent.KEYCODE_UNKNOWN, 0).fixed)
        assertFalse(netflix.fixed)
        assertFalse(RemoteKey(KeyEvent.KEYCODE_UNKNOWN, 490).fixed)
        assertFalse(RemoteKey(KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, 164).fixed)
    }

    @Test
    fun home_is_taken_whole_only_while_the_switch_takes_it() {
        val presses = ButtonPresses()
        val home = RemoteKey(KeyEvent.KEYCODE_HOME, 102)
        var asked = 0
        val takes = { asked++; true }
        assertEquals(Press.Pressed(home), presses.onHome(home, down = true, downTime = 10, takes = takes))
        // A held Home repeats on some remotes; the press stays taken and is not asked about again.
        assertEquals(Press.Taken, presses.onHome(home, down = true, downTime = 10, takes = takes))
        assertEquals(Press.Released(home), presses.onHome(home, down = false, downTime = 10, takes = takes))
        assertEquals(1, asked)
        // Left to the TV, Home goes on whole, and so does a press answered too late.
        assertEquals(Press.Passed, presses.onHome(home, down = true, downTime = 900) { false })
        assertEquals(Press.Passed, presses.onHome(home, down = false, downTime = 900) { false })
        assertEquals(Press.Passed, presses.onHome(home, down = true, downTime = 1_500, late = true) { true })
        assertEquals(Press.Passed, presses.onHome(home, down = false, downTime = 1_500, late = true) { true })
        // Home stays out of the buttons that can be given a job.
        assertEquals(Press.Passed, presses.onKey(home, down = true, downTime = 2_000) { true })
    }

    @Test
    fun two_buttons_that_share_a_key_code_are_told_apart_by_scan_code() {
        // One remote sends three of its app buttons as the same key code.
        val youtube = RemoteKey(196, 485)
        val prime = RemoteKey(196, 490)
        assertFalse(youtube.sameButton(prime))
        assertTrue(youtube.sameButton(RemoteKey(196, 485)))
        // A key that came without a scan code, as from a phone's remote, goes by its key code.
        assertTrue(youtube.sameButton(RemoteKey(196, 0)) && RemoteKey(196, 0).sameButton(prime))
        // With no key code the scan code is all there is.
        assertTrue(RemoteKey(0, 490).sameButton(RemoteKey(0, 490)))
        assertFalse(RemoteKey(0, 490).sameButton(RemoteKey(0, 491)) || RemoteKey(0, 0).sameButton(RemoteKey(0, 0)))
        assertFalse(netflix.sameButton(RemoteKey(KeyEvent.KEYCODE_BUTTON_4, 258)))
    }

    @Test
    fun a_button_for_all_apps_waits_for_the_home_and_keeps_out_of_kids_mode() {
        assertTrue(RemoteButtons.opensAllApps(ready = true, kids = false))
        assertFalse(RemoteButtons.opensAllApps(ready = false, kids = false))
        assertFalse(RemoteButtons.opensAllApps(ready = true, kids = true))
    }

    @Test
    fun a_button_has_one_job_at_a_time() {
        val kodi = RemoteButton(netflix, "open:app:org.xbmc.kodi", "Kodi")
        val red = RemoteButton(RemoteKey(KeyEvent.KEYCODE_PROG_RED, 398), RemoteButtons.HOME, "Lounge")
        val both = RemoteButtons.with(RemoteButtons.with(listOf(jellyfin), red), kodi)
        assertEquals(listOf(red, kodi), both)
        assertEquals(kodi, RemoteButtons.find(both, RemoteKey(KeyEvent.KEYCODE_BUTTON_3, 258)))
        assertNull(RemoteButtons.find(both, RemoteKey(KeyEvent.KEYCODE_BUTTON_4, 259)))
        assertEquals(listOf(red), RemoteButtons.without(both, netflix))
        // No more are kept than a remote has to spare, the oldest going first.
        val many = (1..40).fold(emptyList<RemoteButton>()) { kept, n -> RemoteButtons.with(kept, RemoteButton(RemoteKey(0, 400 + n), "open:app:tv.a$n", "A$n")) }
        assertEquals(RemoteButtons.MOST, many.size)
        assertEquals("A40", many.last().title)
    }

    @Test
    fun a_press_whose_job_could_not_be_done_is_given_back_whole() {
        val presses = ButtonPresses()
        assertEquals(Press.Pressed(netflix), presses.onKey(netflix, down = true, downTime = 10) { true })
        presses.giveBack(netflix)
        assertEquals(Press.Passed, presses.onKey(netflix, down = false, downTime = 10) { true })
    }

    @Test
    fun the_tv_controls_button_goes_by_what_is_on_the_screen() {
        fun now(ready: Boolean = true, kids: Boolean = false, watched: Boolean = true, hasSheet: Boolean = true, shown: Boolean = true, inFront: Boolean = false) =
            ControlsButton.now(ready, kids, watched, hasSheet, shown, inFront)
        assertEquals(ControlsButton.Panel, now())
        assertEquals(ControlsButton.HomeSheet, now(inFront = true))
        // A TV whose home has no such sheet gets the panel there too, whatever a switch it never shows says.
        assertEquals(ControlsButton.Panel, now(hasSheet = false, shown = false, inFront = true))
        // Turned off in Settings, in Kids mode, under the screensaver or before the home is read, the button is left alone.
        for (inFront in listOf(true, false)) {
            assertEquals(ControlsButton.OwnJob, now(shown = false, inFront = inFront))
            assertEquals(ControlsButton.OwnJob, now(kids = true, inFront = inFront))
            assertEquals(ControlsButton.OwnJob, now(watched = false, inFront = inFront))
            assertEquals(ControlsButton.OwnJob, now(ready = false, inFront = inFront))
        }
    }

    @Test
    fun what_is_kept_comes_back_as_it_went() {
        val odd = RemoteButton(RemoteKey(0, 490), "open:input:hdmi 2", "Büro\tTV\n& Café")
        val kept = RemoteButtons.encode(listOf(jellyfin, odd))
        assertEquals(listOf(jellyfin, odd.copy(title = "Büro TV & Café")), RemoteButtons.decode(kept))
        assertEquals(emptyList<RemoteButton>(), RemoteButtons.decode(null))
        assertEquals(emptyList<RemoteButton>(), RemoteButtons.decode(""))
        // A line that is not a button is passed over, and so is one for a key that keeps its job.
        val mixed = "junk\n190\t258\topen:app:tv.a\tA\n4\t158\topen:app:tv.b\tB\n190\tx\topen:app:tv.c\tC\n191\t259\t\tD"
        assertEquals(listOf(RemoteButton(netflix, "open:app:tv.a", "A")), RemoteButtons.decode(mixed))
    }

    @Test
    fun the_home_hears_buttons_only_while_it_asks() {
        val first: (RemoteKey) -> Unit = {}
        val second: (RemoteKey) -> Unit = {}
        assertNull(RemoteButtonKeys.listener.value)
        val tryingHome: () -> Unit = {}
        RemoteButtonKeys.listenForHome(tryingHome)
        RemoteButtonKeys.stopListeningForHome {}
        assertEquals(tryingHome, RemoteButtonKeys.homeListener.value)
        RemoteButtonKeys.stopListeningForHome(tryingHome)
        assertNull(RemoteButtonKeys.homeListener.value)
        RemoteButtonKeys.listen(first)
        RemoteButtonKeys.listen(second)
        // A screen that has already been replaced does not end the listening of the one that replaced it.
        RemoteButtonKeys.stopListening(first)
        assertEquals(second, RemoteButtonKeys.listener.value)
        RemoteButtonKeys.stopListening(second)
        assertNull(RemoteButtonKeys.listener.value)
        // The service is on from when Android starts it until it stops, and can be asked to stop.
        var stopped = 0
        assertFalse(RemoteButtonKeys.on.value)
        RemoteButtonKeys.serviceOn { stopped++ }
        assertTrue(RemoteButtonKeys.on.value)
        RemoteButtonKeys.turnOff()
        RemoteButtonKeys.serviceOn(null)
        RemoteButtonKeys.turnOff()
        assertEquals(1, stopped)
        assertFalse(RemoteButtonKeys.on.value)
    }
}
