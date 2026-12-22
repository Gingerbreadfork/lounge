package tv.lounge.feature.home.notifications

import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.FrameLayout
import androidx.core.content.ContextCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import tv.lounge.design.LoungeColors
import tv.lounge.feature.home.R
import tv.lounge.feature.home.hearBack
import tv.lounge.feature.home.tv.volumeChanges
import tv.lounge.feature.home.tv.volumeMoved
import tv.lounge.platform.HomeAlert

/** Whether the sleep timer's last minute is told of: not under the screensaver, not to a child, and not over a pop-up, which has the same place. */
fun tellsLastMinute(lastMinute: Boolean, screensaver: Boolean, kids: Boolean, popUp: Boolean): Boolean =
    lastMinute && !screensaver && !kids && !popUp

/** What a key does while the card of the last minute is up. */
internal enum class LastMinutePress {
    /** The key only does its own job. */
    Own,
    /** The timer gets more time, and the key does its own job as well. */
    MoreAndOwn,
    /** The timer gets more time, and that is all the key does. */
    More,
}

internal fun lastMinutePress(keyCode: Int): LastMinutePress = when (keyCode) {
    KeyEvent.KEYCODE_POWER, KeyEvent.KEYCODE_TV_POWER, KeyEvent.KEYCODE_STB_POWER, KeyEvent.KEYCODE_AVR_POWER,
    KeyEvent.KEYCODE_SLEEP, KeyEvent.KEYCODE_SOFT_SLEEP, KeyEvent.KEYCODE_WAKEUP,
    -> LastMinutePress.Own
    KeyEvent.KEYCODE_HOME,
    KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN, KeyEvent.KEYCODE_VOLUME_MUTE, KeyEvent.KEYCODE_MUTE,
    -> LastMinutePress.MoreAndOwn
    else -> LastMinutePress.More
}

/** Follows the keys around the card, so one it takes is taken until it comes up and the app in front never sees half of it. */
internal class LastMinuteKeys(private val more: () -> Unit) {
    private data class Held(val keyCode: Int, val scanCode: Int, val downTime: Long)

    private var held: Held? = null

    /** Whether a key taken here has yet to come up. */
    val holding: Boolean get() = held != null

    /**
     * Whether [event] stops here. A key held since before the card came [up] is not a press of it,
     * and one answered [late] has already gone to the app in front.
     */
    fun onKey(event: KeyEvent, up: Boolean, late: Boolean = false): Boolean {
        val key = Held(event.keyCode, event.scanCode, event.downTime)
        val down = event.action == KeyEvent.ACTION_DOWN
        if (held == key) {
            if (!down) held = null
            return true
        }
        // Another press means the last one came up unseen.
        if (down) held = null
        if (!up || !down || event.repeatCount > 0) return false
        val press = lastMinutePress(event.keyCode)
        if (press == LastMinutePress.Own) return false
        if (press == LastMinutePress.More && !late) held = key
        more()
        return held != null
    }
}

/**
 * The card that says the sleep timer is about to turn the TV off, in the corner the pop-ups use.
 * Any key while it is up asks for [more] time. The key service draws it where that is on, else
 * Lounge does over other apps or in its own window, wherever it may. Used on the main thread only.
 */
class LastMinuteCard(private val context: Context, private val alerts: AlertPopups, private val colors: () -> LoungeColors, private val more: () -> Unit) {
    private class Up(val root: View, val byService: Boolean, val takesFocus: Boolean, val remove: () -> Unit)

    private val main = Handler(Looper.getMainLooper())
    private var wanted = false
    private var up: Up? = null
    /** A window with its card already unseen that stays until the key it took comes up, so the app in front is not given the rest of that key. */
    private var fading: Up? = null
    private val fadeEnds = Runnable { endFade() }
    private val keys = LastMinuteKeys(::giveMore)
    /** A TV keeps the volume keys to itself, so a press of one is known by the volume it moves. */
    private val volume = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent?) {
            if (up != null && intent != null && volumeMoved(intent)) giveMore()
        }
    }
    private val takesKeysNow = MutableStateFlow(false)

    /** Whether the key service is to ask for the remote's keys: while it draws the card, and until a key taken comes up. */
    val takesKeys: StateFlow<Boolean> = takesKeysNow.asStateFlow()

    /** The key service while it runs. The card moves to it or away from it as it comes and goes. */
    var service: Context? = null
        set(value) {
            if (field === value) return
            field = value
            takeDown()
            putUp()
        }

    /** Puts the card up or takes it down. */
    fun want(on: Boolean) {
        wanted = on
        if (on) putUp() else takeDown()
    }

    /** Looks again for a place, as when the home comes back on the screen. */
    fun again() = putUp()

    /** The home's window is going, and a card inside it with it. */
    fun homeGone() {
        if (up?.let { !it.byService && !it.takesFocus } == true) takeDown()
    }

    /** Whether [event] stops here instead of reaching the app in front. [late] is one Android has already passed on. */
    fun onKey(event: KeyEvent, late: Boolean = false): Boolean {
        if (up == null && !keys.holding) return false
        val taken = keys.onKey(event, up != null, late)
        if (!keys.holding) endFade()
        askForKeys()
        return taken
    }

    private fun giveMore() {
        wanted = false
        takeDown()
        more()
    }

    private fun putUp() {
        if (!wanted || up != null) return
        endFade()
        up = byService() ?: overApps() ?: inHome()
        if (up == null) {
            Log.i("Lounge", "sleep timer: no place for the card of the last minute")
        } else {
            runCatching { ContextCompat.registerReceiver(context, volume, volumeChanges(), ContextCompat.RECEIVER_NOT_EXPORTED) }
        }
        askForKeys()
    }

    private fun takeDown() {
        val shown = up ?: return
        up = null
        runCatching { context.unregisterReceiver(volume) }
        if (shown.takesFocus && keys.holding) {
            // The card alone, since a window whose root is unseen loses the keys at once.
            (shown.root as ViewGroup).getChildAt(0).visibility = View.INVISIBLE
            fading = shown
            main.postDelayed(fadeEnds, KEY_UP_WITHIN_MS)
        } else {
            shown.remove()
        }
        askForKeys()
    }

    private fun endFade() {
        main.removeCallbacks(fadeEnds)
        fading?.remove()
        fading = null
    }

    /** Settled once the key at hand has been answered, since Android gives back a key still waiting when the service stops asking. */
    private fun askForKeys() {
        main.post { takesKeysNow.value = up?.byService == true || (service != null && keys.holding) }
    }

    private fun card(host: Context, corner: Corner): View {
        val words = HomeAlert(host.getString(R.string.power_sleep_timer_ending), host.getString(R.string.power_sleep_timer_more), image = null, seconds = 0)
        return popUpCard(host, colors(), words, corner).first
    }

    private fun byService(): Up? {
        val host = service ?: return null
        val corner = Corner(host)
        // The keys come through the service, so the app in front keeps its focus.
        return inWindow(host, card(host, corner), corner.window(WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY, WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE), byService = true)
    }

    private fun overApps(): Up? {
        if (!alerts.overApps()) return null
        val corner = Corner(context)
        // Only a window with focus is given the keys.
        val root = KeyRoot(context).apply { addView(card(context, corner)) }
        return inWindow(context, root, corner.window(WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL), byService = false)
    }

    private fun inWindow(host: Context, root: View, place: WindowManager.LayoutParams, byService: Boolean): Up? {
        val windows = host.getSystemService(WindowManager::class.java) ?: return null
        if (runCatching { windows.addView(root, place) }.onFailure { Log.w("Lounge", "sleep timer: the card was refused a window", it) }.isFailure) return null
        return Up(root, byService, takesFocus = !byService) { runCatching { windows.removeView(root) } }
    }

    private fun inHome(): Up? {
        val home = alerts.homeWindow() ?: return null
        val corner = Corner(context)
        val card = card(context, corner)
        if (runCatching { home.addView(card, corner.inside()) }.isFailure) return null
        return Up(card, byService = false, takesFocus = false) { runCatching { home.removeView(card) } }
    }

    /** The card's own window over another app, which has the keys while it is up. */
    @SuppressLint("ViewConstructor")
    private inner class KeyRoot(context: Context) : FrameLayout(context) {
        /** Home never reaches a window, which hears of it this way. */
        private val home = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent?) {
                if (intent?.getStringExtra("reason") == "homekey") press(KeyEvent.KEYCODE_HOME)
            }
        }
        private var hearsHome = false

        init {
            isFocusable = true
            isFocusableInTouchMode = true
        }

        override fun onAttachedToWindow() {
            super.onAttachedToWindow()
            requestFocus()
            hearBack { press(KeyEvent.KEYCODE_BACK) }
            @Suppress("DEPRECATION")
            hearsHome = runCatching { ContextCompat.registerReceiver(context, home, IntentFilter(Intent.ACTION_CLOSE_SYSTEM_DIALOGS), ContextCompat.RECEIVER_NOT_EXPORTED) }.isSuccess
        }

        override fun onDetachedFromWindow() {
            if (hearsHome) runCatching { context.unregisterReceiver(home) }
            hearsHome = false
            super.onDetachedFromWindow()
        }

        /** A press that did not come as a key of its own. */
        private fun press(keyCode: Int) {
            onKey(KeyEvent(KeyEvent.ACTION_DOWN, keyCode))
            onKey(KeyEvent(KeyEvent.ACTION_UP, keyCode))
        }

        // A key left alone goes on to Android's own handling, which is where the volume keys work.
        override fun dispatchKeyEvent(event: KeyEvent): Boolean = onKey(event) || super.dispatchKeyEvent(event)
    }

    private companion object {
        /** Longer than any press of a key lasts. */
        const val KEY_UP_WITHIN_MS = 5_000L
    }
}
