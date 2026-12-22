package tv.lounge.feature.home.notifications

import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.media.AudioManager
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.TextView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowLooper
import org.robolectric.shadows.ShadowSettings
import org.robolectric.shadows.ShadowWindowManagerImpl
import tv.lounge.design.LoungeColors
import tv.lounge.platform.HomeAlert

/** The card of the sleep timer's last minute: where it is drawn, and what each key does while it is up. */
@RunWith(RobolectricTestRunner::class)
class LastMinuteTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val popups = AlertPopups(context, sounds = { null }) { LoungeColors.Dusk }
    private val home = FrameLayout(context)
    private var more = 0
    private val card = LastMinuteCard(context, popups, { LoungeColors.Dusk }) { more++ }
    private val service = object : ContextWrapper(context) {}

    private fun settle() = ShadowLooper.idleMainLooper()

    private fun words(view: View): List<String> = when (view) {
        is TextView -> listOf(view.text.toString())
        is ViewGroup -> (0 until view.childCount).flatMap { words(view.getChildAt(it)) }
        else -> emptyList()
    }

    private fun windows(): List<View> = (shadowOf(context.getSystemService(WindowManager::class.java)) as ShadowWindowManagerImpl).views

    private fun place(view: View) = view.layoutParams as WindowManager.LayoutParams

    private fun key(code: Int, down: Boolean, downTime: Long = 100, repeat: Int = 0) =
        KeyEvent(downTime, downTime, if (down) KeyEvent.ACTION_DOWN else KeyEvent.ACTION_UP, code, repeat)

    @Test
    fun it_is_told_of_only_where_someone_may_answer() {
        assertTrue(tellsLastMinute(lastMinute = true, screensaver = false, kids = false, popUp = false))
        assertFalse(tellsLastMinute(lastMinute = false, screensaver = false, kids = false, popUp = false))
        assertFalse(tellsLastMinute(lastMinute = true, screensaver = true, kids = false, popUp = false))
        assertFalse(tellsLastMinute(lastMinute = true, screensaver = false, kids = true, popUp = false))
        assertFalse(tellsLastMinute(lastMinute = true, screensaver = false, kids = false, popUp = true))
    }

    @Test
    fun any_key_gives_more_time_and_most_go_no_further() {
        for (code in listOf(KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_BUTTON_3)) assertEquals(LastMinutePress.More, lastMinutePress(code))
        for (code in listOf(KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_MUTE, KeyEvent.KEYCODE_HOME)) assertEquals(LastMinutePress.MoreAndOwn, lastMinutePress(code))
        for (code in listOf(KeyEvent.KEYCODE_POWER, KeyEvent.KEYCODE_TV_POWER, KeyEvent.KEYCODE_SLEEP)) assertEquals(LastMinutePress.Own, lastMinutePress(code))
    }

    @Test
    fun a_press_is_taken_whole_and_a_key_held_from_before_is_not() {
        var asked = 0
        val keys = LastMinuteKeys { asked++ }
        val ok = KeyEvent.KEYCODE_DPAD_CENTER
        assertTrue(keys.onKey(key(ok, down = true), up = true))
        // The card is down by now, and the rest of the press is still not the film's.
        assertTrue(keys.onKey(key(ok, down = true, repeat = 1), up = false))
        assertTrue(keys.onKey(key(ok, down = false), up = false))
        assertFalse(keys.holding)
        assertFalse(keys.onKey(key(ok, down = true, downTime = 200), up = false))
        assertEquals(1, asked)
        // Fast forward held since before the card came up goes on until it is let go.
        val forward = KeyEvent.KEYCODE_MEDIA_FAST_FORWARD
        assertFalse(keys.onKey(key(forward, down = true, downTime = 50, repeat = 9), up = true))
        assertFalse(keys.onKey(key(forward, down = false, downTime = 50), up = true))
        assertEquals(1, asked)
        // An answer that comes too late gives the time and cannot take the key back.
        assertFalse(keys.onKey(key(ok, down = true, downTime = 300), up = true, late = true))
        assertFalse(keys.onKey(key(ok, down = false, downTime = 300), up = false))
        assertEquals(2, asked)
        // A press whose end was never seen does not hold on to the next.
        assertTrue(keys.onKey(key(ok, down = true, downTime = 400), up = true))
        assertFalse(keys.onKey(key(forward, down = true, downTime = 500), up = false))
        assertFalse(keys.holding)
    }

    @Test
    fun the_key_service_draws_it_and_leaves_the_film_its_focus() {
        ShadowSettings.setCanDrawOverlays(true)
        card.service = service
        assertTrue(windows().isEmpty())
        card.want(true)
        settle()
        val shown = windows().single()
        assertEquals(listOf("The TV turns off in a minute", "Press any button for 15 more minutes"), words(shown))
        assertEquals(WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY, place(shown).type)
        assertTrue(place(shown).flags and WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE != 0)
        assertTrue(card.takesKeys.value)
        assertTrue(card.onKey(key(KeyEvent.KEYCODE_DPAD_CENTER, down = true)))
        settle()
        assertEquals(1, more)
        assertTrue(windows().isEmpty())
        // The service still has to hear the key come up.
        assertTrue(card.takesKeys.value)
        assertTrue(card.onKey(key(KeyEvent.KEYCODE_DPAD_CENTER, down = false)))
        assertTrue("not before the key is answered", card.takesKeys.value)
        settle()
        assertFalse(card.takesKeys.value)
        assertFalse(card.onKey(key(KeyEvent.KEYCODE_DPAD_CENTER, down = true, downTime = 900)))
        // With nobody pressing anything it goes as it came.
        card.want(true)
        card.want(false)
        settle()
        assertTrue(windows().isEmpty())
        assertFalse(card.takesKeys.value)
        assertEquals(1, more)
    }

    @Test
    fun over_other_apps_its_window_has_the_keys_until_the_press_ends() {
        ShadowSettings.setCanDrawOverlays(true)
        popups.homeWindow = { home }
        card.want(true)
        settle()
        val shown = windows().single()
        assertEquals(WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, place(shown).type)
        assertEquals(0, place(shown).flags and WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE)
        assertTrue(shown.dispatchKeyEvent(key(KeyEvent.KEYCODE_BACK, down = true)))
        assertEquals(1, more)
        // Unseen at once. Its window has the keys until this one has come up.
        assertEquals(View.VISIBLE, shown.visibility)
        assertEquals(View.INVISIBLE, (shown as ViewGroup).getChildAt(0).visibility)
        assertEquals(1, windows().size)
        assertTrue(shown.dispatchKeyEvent(key(KeyEvent.KEYCODE_BACK, down = false)))
        assertTrue(windows().isEmpty())
        // A volume key is not kept from its own job.
        card.want(true)
        assertFalse(windows().single().dispatchKeyEvent(key(KeyEvent.KEYCODE_VOLUME_UP, down = true, downTime = 300)))
        assertEquals(2, more)
        assertTrue(windows().isEmpty())
        // Home is only heard of, and counts all the same.
        card.want(true)
        settle()
        @Suppress("DEPRECATION")
        context.sendBroadcast(Intent(Intent.ACTION_CLOSE_SYSTEM_DIALOGS).putExtra("reason", "homekey"))
        settle()
        assertEquals(3, more)
        assertTrue(windows().isEmpty())
        assertFalse(card.takesKeys.value)
    }

    @Test
    fun a_volume_that_moves_is_a_press_though_no_key_is_seen() {
        fun volume(from: Int, to: Int, stream: Int = AudioManager.STREAM_MUSIC) {
            context.sendBroadcast(
                Intent("android.media.VOLUME_CHANGED_ACTION").putExtra("android.media.EXTRA_VOLUME_STREAM_TYPE", stream)
                    .putExtra("android.media.EXTRA_PREV_VOLUME_STREAM_VALUE", from).putExtra("android.media.EXTRA_VOLUME_STREAM_VALUE", to),
            )
            settle()
        }
        card.service = service
        volume(5, 6)
        assertEquals(0, more)
        card.want(true)
        settle()
        volume(6, 6)
        volume(3, 4, AudioManager.STREAM_ALARM)
        assertEquals(0 to 1, more to windows().size)
        volume(6, 7)
        assertEquals(1 to 0, more to windows().size)
        // The rest of a held volume key is no second press.
        volume(7, 8)
        assertEquals(1, more)
    }

    @Test
    fun in_the_homes_own_window_the_home_hands_it_the_keys() {
        ShadowSettings.setCanDrawOverlays(false)
        // Nowhere to draw it, nothing happens until the home is back on the screen.
        card.want(true)
        assertFalse(card.onKey(key(KeyEvent.KEYCODE_DPAD_CENTER, down = true)))
        popups.homeWindow = { home }
        card.again()
        assertEquals(1, home.childCount)
        assertTrue(card.onKey(key(KeyEvent.KEYCODE_DPAD_CENTER, down = true)))
        assertTrue(card.onKey(key(KeyEvent.KEYCODE_DPAD_CENTER, down = false)))
        assertEquals(1 to 0, more to home.childCount)
    }

    @Test
    fun it_moves_with_the_key_service() {
        ShadowSettings.setCanDrawOverlays(false)
        card.service = service
        card.want(true)
        assertEquals(1, windows().size)
        popups.homeWindow = { home }
        card.service = null
        assertEquals(0 to 1, windows().size to home.childCount)
        card.service = service
        assertEquals(1 to 0, windows().size to home.childCount)
        card.want(false)
    }

    @Test
    fun a_pop_up_says_while_it_has_the_place() {
        ShadowSettings.setCanDrawOverlays(true)
        assertFalse(popups.showing.value)
        popups.show(HomeAlert("Someone is at the door", null, null, 20))
        popups.show(HomeAlert("Someone is at the door again", null, null, 20))
        settle()
        assertTrue(popups.showing.value)
        ShadowLooper.runUiThreadTasksIncludingDelayedTasks()
        assertFalse(popups.showing.value)
    }
}
