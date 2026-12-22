package tv.lounge.platform

import android.os.Handler
import android.os.Looper
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Whether a screensaver is up, be it the TV's or Lounge's own over another app. [heard] is called
 * whenever the TV speaks of its own, and when Lounge's own changes the answer. Call on the main thread.
 */
class ScreensaverWatch(private val heard: (showing: Boolean) -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val given = Runnable { own(false) }
    /** Whether the TV's is up, which may be the one Lounge draws for it. */
    @Volatile var tvsUp = false
        private set
    private var own = false
    private val up = MutableStateFlow(false)
    val showing: StateFlow<Boolean> = up.asStateFlow()

    /** The TV says its screensaver has come up or gone. Its end is news even when its start went unseen. */
    fun tvs(shown: Boolean) {
        tvsUp = shown
        up.value = tvsUp || own
        heard(up.value)
    }

    /** Lounge's own is on the screen, or a key has ended it. */
    fun own(shown: Boolean) {
        main.removeCallbacks(given)
        own = shown
        val now = tvsUp || own
        if (up.value == now) return
        up.value = now
        heard(now)
    }

    /**
     * Something has covered Lounge's own. The TV's screensaver may be about to say it is up, and
     * then the two are one to everyone told; anything else is a person who has gone to another app.
     */
    fun ownCovered() {
        main.removeCallbacks(given)
        if (own) main.postDelayed(given, TAKES_OVER_WITHIN_MS)
    }

    /** The screen going off ends whichever is up, which [heard] is not called for. */
    fun screenOff() {
        main.removeCallbacks(given)
        tvsUp = false
        own = false
        up.value = false
    }

    private companion object {
        const val TAKES_OVER_WITHIN_MS = 1_000L
    }
}
