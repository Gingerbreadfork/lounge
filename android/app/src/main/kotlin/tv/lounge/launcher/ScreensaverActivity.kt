package tv.lounge.launcher

import android.content.Intent
import android.content.res.Resources
import android.os.Bundle
import android.view.KeyEvent
import android.view.MotionEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.core.view.WindowCompat
import java.lang.ref.WeakReference
import tv.lounge.design.SpokenResources

/**
 * Lounge's screensaver over the app in front, for a remote button on a TV whose own screensaver
 * Lounge cannot start. Any key ends it and leads back to that app.
 */
class ScreensaverActivity : ComponentActivity() {
    private val spoken = SpokenResources(this)

    /** Whether a key went down here, so the end of an earlier press ends nothing. */
    private var pressed = false

    override fun getResources(): Resources = spoken.over(super.getResources())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        setContent { LoungeScreensaver(application as LoungeApplication) }
    }

    override fun onStart() {
        super.onStart()
        shown = WeakReference(this)
        // The next slide waits in the picture cache, as in AmbientDreamService.
        (application as LoungeApplication).pictureRelease.screensaver(this, true)
        (application as LoungeApplication).updates.noteScreensaver(true)
    }

    /** Something else has come up, such as the TV's own screensaver after a while. */
    override fun onStop() {
        super.onStop()
        if (shown?.get() === this) shown = null
        (application as LoungeApplication).pictureRelease.screensaver(this, false)
        // Ended by a key. Otherwise the TV's own screensaver may be over this one.
        if (isFinishing) (application as LoungeApplication).updates.noteScreensaver(false)
        finish()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        when (event.keyCode) {
            KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN, KeyEvent.KEYCODE_VOLUME_MUTE -> return super.dispatchKeyEvent(event)
        }
        if (event.action == KeyEvent.ACTION_DOWN) pressed = true else if (pressed) finish()
        return true
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        finish()
        return true
    }

    companion object {
        private var shown: WeakReference<ScreensaverActivity>? = null

        val isShown: Boolean get() = shown?.get() != null

        /** Ends the one on show. False when there is none. */
        fun end(): Boolean = shown?.get()?.let { it.finish(); true } ?: false

        fun intent(app: LoungeApplication): Intent = Intent(app, ScreensaverActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
}
