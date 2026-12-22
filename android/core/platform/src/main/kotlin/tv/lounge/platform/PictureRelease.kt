package tv.lounge.platform

import android.os.Handler
import android.os.Looper

/**
 * Calls [letGo] once neither the home nor a screensaver has been shown for [afterMs], so a
 * quick trip to another app and back keeps the pictures. Call on the main thread.
 */
class PictureRelease(private val afterMs: Long, private val letGo: () -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val release = Runnable { letGo() }
    private var home = false
    private val screensavers = HashSet<Any>()

    fun home(shown: Boolean) {
        home = shown
        follow()
    }

    /** Notes that [screensaver] is [shown] or gone. One can come up before another has left. */
    fun screensaver(screensaver: Any, shown: Boolean) {
        if (shown) screensavers.add(screensaver) else screensavers.remove(screensaver)
        follow()
    }

    private fun follow() {
        main.removeCallbacks(release)
        if (!home && screensavers.isEmpty()) main.postDelayed(release, afterMs)
    }
}
