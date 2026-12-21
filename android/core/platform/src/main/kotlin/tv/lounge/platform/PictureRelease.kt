package tv.lounge.platform

import android.os.Handler
import android.os.Looper

/**
 * Calls [letGo] once neither the home nor the screensaver has been shown for [afterMs], so a
 * quick trip to another app and back keeps the pictures. Call on the main thread.
 */
class PictureRelease(private val afterMs: Long, private val letGo: () -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val release = Runnable { letGo() }
    private var home = false
    private var screensaver = false

    fun home(shown: Boolean) {
        home = shown
        follow()
    }

    fun screensaver(shown: Boolean) {
        screensaver = shown
        follow()
    }

    private fun follow() {
        main.removeCallbacks(release)
        if (!home && !screensaver) main.postDelayed(release, afterMs)
    }
}
