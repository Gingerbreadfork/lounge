package tv.lounge.launcher

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.AccessibilityServiceInfo
import android.content.Intent
import android.os.SystemClock
import android.util.Log
import android.view.KeyEvent
import android.view.accessibility.AccessibilityEvent
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import tv.lounge.feature.home.canStartWith
import tv.lounge.platform.ButtonPresses
import tv.lounge.platform.Press
import tv.lounge.platform.RemoteButton
import tv.lounge.platform.RemoteButtonKeys
import tv.lounge.platform.RemoteButtons
import tv.lounge.platform.RemoteKey

/**
 * Lets a remote button open something other than what it was made for. Android hands this
 * service each key before the app in front, and only while the person allows it under
 * Accessibility. It asks for no events and reads nothing that is on the screen.
 */
class RemoteButtonService : AccessibilityService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val presses = ButtonPresses()
    private var buttons: List<RemoteButton> = emptyList()
    private var filtering = false
    private var watching: Job? = null

    override fun onServiceConnected() {
        val app = application as LoungeApplication
        filtering = false
        watching?.cancel()
        watching = scope.launch {
            combine(app.prefs.remoteButtons, RemoteButtonKeys.listener) { kept, listener -> kept to (listener != null) }.collect { (kept, listening) ->
                buttons = kept
                filterKeys(kept.isNotEmpty() || listening)
            }
        }
        scope.launch { app.prefs.setRemoteButtonsExpected(true) }
        RemoteButtonKeys.serviceOn(::disableSelf)
    }

    /** Asks Android for the keys only while a button has a new job or a screen is asking which one is meant. */
    private fun filterKeys(on: Boolean) {
        if (on == filtering) return
        val info = serviceInfo ?: return
        info.flags = if (on) info.flags or AccessibilityServiceInfo.FLAG_REQUEST_FILTER_KEY_EVENTS else info.flags and AccessibilityServiceInfo.FLAG_REQUEST_FILTER_KEY_EVENTS.inv()
        serviceInfo = info
        filtering = on
    }

    override fun onKeyEvent(event: KeyEvent): Boolean {
        val listener = RemoteButtonKeys.listener.value
        val late = SystemClock.uptimeMillis() - event.eventTime > ButtonPresses.IN_TIME_MS
        val press = presses.onKey(RemoteKey(event.keyCode, event.scanCode), event.action == KeyEvent.ACTION_DOWN, event.downTime, late) { key ->
            listener != null || jobOf(key) != null
        }
        return when (press) {
            Press.Passed -> false
            Press.Taken -> true
            // A job is done as the button goes down. A screen that asks is told as it comes up, so
            // what that screen then draws does not hold up the answer to the release.
            is Press.Pressed -> {
                if (listener == null) jobOf(press.key)?.let(::open)
                true
            }
            is Press.Released -> {
                listener?.invoke(press.key)
                true
            }
        }
    }

    /** What [key] opens now, or null for a button left alone and for one whose app or input the TV no longer has. */
    private fun jobOf(key: RemoteKey): RemoteButton? {
        val button = RemoteButtons.find(buttons, key) ?: return null
        if (button.action == RemoteButtons.HOME || button.action == RemoteButtons.ASK) return button
        // With no address to tell, the button is left to its own job.
        if (button.action == RemoteButtons.TELL) return button.takeIf { (application as LoungeApplication).coreOrNull?.tellsHome() == true }
        val snapshot = (application as LoungeApplication).coreOrNull?.snapshots?.value ?: return null
        return button.takeIf { snapshot.revision > 0uL && canStartWith(snapshot, it.action) }
    }

    private fun open(button: RemoteButton) {
        if (button.action == RemoteButtons.HOME) {
            val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME).setClass(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            runCatching { startActivity(home) }.onFailure { Log.w(TAG, "a button did not open the home", it) }
            return
        }
        if (button.action == RemoteButtons.ASK) {
            val listen = Intent(MainActivity.ACTION_LISTEN).setClass(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            runCatching { startActivity(listen) }.onFailure { Log.w(TAG, "a button did not start Lounge listening", it) }
            return
        }
        val core = (application as LoungeApplication).coreOrNull ?: return
        // The core reads its store to open something, so it is kept off the thread the keys arrive on.
        scope.launch(Dispatchers.Default) {
            if (button.action == RemoteButtons.TELL) {
                core.tellButton(toldName(button.key))
            } else {
                core.perform(button.action).onFailure { Log.w(TAG, "a button did not open ${button.action}", it) }
            }
        }
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) = Unit

    override fun onInterrupt() = Unit

    override fun onUnbind(intent: Intent?): Boolean {
        watching?.cancel()
        RemoteButtonKeys.serviceOn(null)
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        RemoteButtonKeys.serviceOn(null)
        scope.cancel()
        super.onDestroy()
    }

    private companion object {
        const val TAG = "Lounge"
    }
}

/**
 * The name the home is told a button by: Android's own name for the key in lower case, such as
 * "prog_red", which stays the same in every language, or the scan code where the key has no name.
 */
internal fun toldName(key: tv.lounge.platform.RemoteKey): String {
    val named = KeyEvent.keyCodeToString(key.keyCode).removePrefix("KEYCODE_").lowercase()
    return if (key.keyCode == KeyEvent.KEYCODE_UNKNOWN || named.toIntOrNull() != null) "scan_${key.scanCode}" else named
}
