package tv.lounge.launcher

import android.os.PowerManager
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import tv.lounge.platform.ScreensaverButton
import tv.lounge.power.PowerStatus

/**
 * Starts and ends the screensaver for the remote button given to it. The one the TV is set to
 * comes up through Power Setup, and Lounge's own where that cannot be done.
 */
internal class ScreensaverSwitch(private val app: LoungeApplication, private val scope: CoroutineScope) {
    private var working: Job? = null

    /** What a press does now. */
    fun now(): ScreensaverButton = ScreensaverButton.now(
        awake = app.getSystemService(PowerManager::class.java)?.isInteractive != false,
        ours = ScreensaverActivity.isShown,
        showing = app.screensaver.value,
        canEnd = app.power.status.value is PowerStatus.Ready,
    )

    /** Does what [now] says. A press while the last one is still being carried out does nothing. */
    fun press() {
        if (working?.isActive == true) return
        val job = now()
        working = scope.launch {
            when (job) {
                ScreensaverButton.OwnJob -> Unit
                ScreensaverButton.End -> if (!ScreensaverActivity.end()) app.power.endScreensaver()
                ScreensaverButton.Start -> if (!startsTheTvs() && now() == ScreensaverButton.Start) showOurs()
            }
        }
    }

    private suspend fun startsTheTvs(): Boolean = withTimeoutOrNull(TV_ANSWERS_MS) { app.power.startScreensaver() } == true

    private fun showOurs() {
        runCatching { app.startActivity(ScreensaverActivity.intent(app)) }.onFailure { Log.w("Lounge", "a button did not start the screensaver", it) }
    }

    private companion object {
        /** How long the TV is given to start its own. */
        const val TV_ANSWERS_MS = 5_000L
    }
}
