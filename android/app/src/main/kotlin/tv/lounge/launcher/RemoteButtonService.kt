package tv.lounge.launcher

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.AccessibilityServiceInfo
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Resources
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.view.KeyEvent
import android.view.accessibility.AccessibilityEvent
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import tv.lounge.design.SpokenResources
import tv.lounge.feature.home.tv.ControlsPanel
import tv.lounge.feature.home.tv.ControlsPanelRows
import tv.lounge.feature.home.tv.LookOver
import tv.lounge.feature.home.tv.canStartWith
import tv.lounge.feature.home.tv.firstRunSinceBoot
import tv.lounge.platform.AllAppsAsk
import tv.lounge.platform.ButtonPresses
import tv.lounge.platform.ControlsButton
import tv.lounge.platform.HomeButton
import tv.lounge.platform.HomeJob
import tv.lounge.platform.HomePresses
import tv.lounge.platform.Holds
import tv.lounge.platform.ListenAsk
import tv.lounge.platform.Prefs
import tv.lounge.platform.Press
import tv.lounge.platform.RemoteButton
import tv.lounge.platform.RemoteButtonKeys
import tv.lounge.platform.RemoteButtons
import tv.lounge.platform.RemoteKey
import tv.lounge.platform.ScreensaverButton

/**
 * Lets a remote button do something other than what it was made for, and the Home button open
 * Lounge on a TV where it cannot be the home screen. Android hands this service each key before
 * the app in front, and only while the person allows it under Accessibility. It draws the TV
 * controls, the sleep timer's card and pop-ups over that app, asks for no events and reads nothing on the screen.
 */
class RemoteButtonService : AccessibilityService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val presses = ButtonPresses()
    private val handler = Handler(Looper.getMainLooper())
    private val homePresses = HomePresses(
        HomeButton.HOLD_MS,
        later = { delayMs, block ->
            val run = Runnable(block)
            handler.postDelayed(run, delayMs)
            ({ handler.removeCallbacks(run) })
        },
        act = { job ->
            when (job) {
                HomeJob.Lounge -> openHome()
                HomeJob.TvHome -> openTvHome()
                HomeJob.Heard -> RemoteButtonKeys.homeListener.value?.invoke()
            }
        },
    )
    private var buttons: List<RemoteButton> = emptyList()
    private var homeSwitch = false
    private var filtering = false
    private var watching: Job? = null
    /** The TV controls over the app in front, for the button given to them. */
    private val controls: ControlsPanel by lazy {
        val app = application as LoungeApplication
        ControlsPanel(
            this,
            rows = { first, leave -> app.coreOrNull?.let { core -> ControlsPanelRows(core, app.power, { app.platform.sendKey(it) }, first, leave) } },
            look = { content -> LookOver(app.prefs, app.nowPrefs ?: Prefs.UiPrefs(), app.tier, content) },
        )
    }
    /** The screensaver, for the button given to it. */
    private val screensaver by lazy { ScreensaverSwitch(application as LoungeApplication, scope) }
    private val spoken = SpokenResources(this)
    /** Whether any key has reached the service since Android started it, which stops it opening Lounge at the start. */
    @Volatile private var keyArrived = false

    /** In the chosen language, for what the service draws. */
    override fun getResources(): Resources = spoken.over(super.getResources())

    override fun onServiceConnected() {
        val app = application as LoungeApplication
        val startedAfterBoot = SystemClock.elapsedRealtime()
        Log.i(TAG, "key service started ${startedAfterBoot / 1000} s after the TV was switched on")
        filtering = false
        keyArrived = false
        watching?.cancel()
        watching = scope.launch {
            val asked = combine(app.prefs.remoteButtons, app.prefs.homeButton, RemoteButtonKeys.listener, RemoteButtonKeys.homeListener) { kept, home, listener, homeListener ->
                buttons = kept
                homeSwitch = home
                Triple(kept.isNotEmpty(), listener != null || homeListener != null, home)
            }
            // Follows whether Lounge works, so a held-back start recovered in place takes Home again.
            combine(asked, RemoteButtonKeys.loungeIsHome, app.working, app.lastMinute.takesKeys) { (changed, listening, home), isHome, working, lastMinute ->
                // Home is asked for only while another home screen is known to answer it.
                lastMinute || HomeButton.wantsKeys(changed, listening, home, isHome, working)
            }.collect(::filterKeys)
        }
        scope.launch { app.prefs.setRemoteButtonsExpected(true) }
        scope.launch {
            if (RemoteButtonKeys.loungeIsHome.value == null) RemoteButtonKeys.noteHome(withContext(Dispatchers.IO) { isHome() })
        }
        RemoteButtonKeys.serviceOn(::disableSelf)
        app.lastMinute.service = this
        app.alerts.service = this
        scope.launch { openAtStart(app, startedAfterBoot) }
    }

    /**
     * Opens Lounge once as the TV starts, where Home is known to reach it, so the TV does not sit on
     * its own home screen. A Lounge held back after crashing at every start, or whose core did not
     * open in time, is left closed, and so is one the person has already pressed a key since.
     */
    private suspend fun openAtStart(app: LoungeApplication, startedAfterBoot: Long) {
        if (!app.prefs.homeButton.first() || !app.prefs.homeButtonSeen.first()) return
        if (!firstRunSinceBoot(OPENED_AT_START, HomeButton.START_WINDOW_MS)) return
        // The TV's own home comes up as it starts, so Lounge goes over it a moment later.
        delay(OPEN_AT_START_AFTER_MS)
        withTimeoutOrNull(CORE_AT_START_MS) { while (!app.coreSettled) delay(100) } ?: return
        if (app.coreOrNull == null) return
        val isHome = withContext(Dispatchers.IO) { isHome() }
        RemoteButtonKeys.noteHome(isHome)
        if (HomeButton.opensAtStart(HomeButton.takes(homeSwitch, working()) { isHome }, startedAfterBoot, keyArrived)) openHome()
    }

    /**
     * Asks Android for the keys only while a button or Home has a new job, a screen is asking which
     * one is meant, or the sleep timer's last minute is on the screen.
     */
    private fun filterKeys(on: Boolean) {
        if (on == filtering) return
        if (!on) homePresses.stop()
        val info = serviceInfo ?: return
        info.flags = if (on) info.flags or AccessibilityServiceInfo.FLAG_REQUEST_FILTER_KEY_EVENTS else info.flags and AccessibilityServiceInfo.FLAG_REQUEST_FILTER_KEY_EVENTS.inv()
        serviceInfo = info
        filtering = on
        RemoteButtonKeys.serviceFiltering(on)
    }

    override fun onKeyEvent(event: KeyEvent): Boolean {
        keyArrived = true
        controls.stir()
        val late = SystemClock.uptimeMillis() - event.eventTime > ButtonPresses.IN_TIME_MS
        // In the sleep timer's last minute any key asks for more time, before it is anything else.
        if ((application as LoungeApplication).lastMinute.onKey(event, late)) return true
        if (event.keyCode == KeyEvent.KEYCODE_HOME) return onHome(event, late)
        val listener = RemoteButtonKeys.listener.value
        val press = presses.onKey(RemoteKey(event.keyCode, event.scanCode), event.action == KeyEvent.ACTION_DOWN, event.downTime, late) { key ->
            listener != null || jobOf(key) != null
        }
        return when (press) {
            Press.Passed -> false
            Press.Taken -> true
            // A job is done as the button goes down. A screen that asks is told as it comes up, so
            // what that screen then draws does not hold up the answer to the release.
            is Press.Pressed -> {
                val opened = listener != null || jobOf(press.key)?.let(::open) != false
                if (!opened) presses.giveBack(press.key)
                opened
            }
            is Press.Released -> {
                listener?.invoke(press.key)
                true
            }
        }
    }

    /**
     * Home opens Lounge as it comes up, and held for [HomeButton.HOLD_MS] it opens the TV's own
     * home screen instead, so the TV's home and its settings stay within reach. A screen finding
     * out whether the TV hands Home over is told instead. Which home answers Home is taken as last
     * read, so nothing is looked up while the key waits.
     */
    private fun onHome(event: KeyEvent, late: Boolean): Boolean {
        controls.close()
        val listening = RemoteButtonKeys.homeListener.value != null
        val press = presses.onHome(RemoteKey(event.keyCode, event.scanCode), event.action == KeyEvent.ACTION_DOWN, event.downTime, late) {
            listening || HomeButton.takes(homeSwitch, working()) { RemoteButtonKeys.loungeIsHome.value != false }
        }
        val heldMs = event.eventTime - event.downTime
        when (press) {
            Press.Passed -> {
                // Home left to the TV with the switch on: the home may have changed since it was last read.
                if (homeSwitch && event.action == KeyEvent.ACTION_DOWN) scope.launch { RemoteButtonKeys.noteHome(withContext(Dispatchers.IO) { isHome() }) }
                return false
            }
            Press.Taken -> Unit
            is Press.Pressed -> {
                if (homeSwitch) scope.launch { (application as LoungeApplication).prefs.setHomeButtonSeen() }
                homePresses.pressed(SystemClock.uptimeMillis() - event.downTime, listening)
            }
            is Press.Released -> homePresses.released(heldMs, listening)
        }
        return true
    }

    /** Whether Lounge started as it should: not held back after crashing at every start, and with its core open. */
    private fun working(): Boolean = (application as LoungeApplication).working.value

    /** Whether Android picks Lounge for Home. Reads the package list, so it is never asked while a key waits. */
    private fun isHome(): Boolean {
        val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
        return runCatching { packageManager.resolveActivity(home, PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName == packageName }.getOrDefault(false)
    }

    private fun openHome() {
        val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME).setClass(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        runCatching { startActivity(home) }.onFailure { Log.w(TAG, "a button did not open the home", it) }
    }

    /** The home screen Android picks for Home, which is the TV's own while Lounge is not the home. */
    private fun openTvHome() {
        val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        runCatching { startActivity(home) }.onFailure { Log.w(TAG, "a held Home did not open the TV's home", it) }
    }

    /** What [key] opens now, or null for a button left alone and for one whose app or input the TV no longer has. */
    private fun jobOf(key: RemoteKey): RemoteButton? {
        val button = RemoteButtons.find(buttons, key) ?: return null
        if (button.action == RemoteButtons.HOME || button.action == RemoteButtons.ASK) return button
        if (button.action == RemoteButtons.CONTROLS) return button.takeIf { controls.isOpen || controlsNow() != ControlsButton.OwnJob }
        if (button.action == RemoteButtons.SCREENSAVER) return button.takeIf { screensaver.now() != ScreensaverButton.OwnJob }
        // With no address to tell, the button is left to its own job.
        if (button.action == RemoteButtons.TELL) return button.takeIf { (application as LoungeApplication).coreOrNull?.tellsHome() == true }
        val snapshot = (application as LoungeApplication).coreOrNull?.snapshots?.value ?: return null
        if (button.action == RemoteButtons.ALL_APPS) return button.takeIf { RemoteButtons.opensAllApps(snapshot.revision > 0uL, snapshot.kids) }
        return button.takeIf { snapshot.revision > 0uL && canStartWith(snapshot, it.action) }
    }

    /** What the button given to the TV controls does as things stand. */
    private fun controlsNow(): ControlsButton {
        val app = application as LoungeApplication
        val snapshot = app.coreOrNull?.snapshots?.value
        return ControlsButton.now(
            ready = snapshot != null && snapshot.revision > 0uL,
            kids = snapshot?.kids == true,
            watched = !app.saver.showing.value && getSystemService(PowerManager::class.java)?.isInteractive != false,
            hasSheet = app.power.hasTvControls,
            shown = app.nowPrefs?.showTvControls != false,
            inFront = MainActivity.homeInFront,
        )
    }

    /** Opens the TV controls, or closes them when they are up. False when they could not be opened. */
    private fun toggleControls(): Boolean {
        if (controls.isOpen) {
            controls.close()
            return true
        }
        return when (controlsNow()) {
            ControlsButton.OwnJob -> false
            ControlsButton.HomeSheet -> true.also { (application as LoungeApplication).platform.toggleTvControls() }
            ControlsButton.Panel -> controls.open()
        }
    }

    /** Does the job of [button]. False when it could not, and the button is to do what it was made for. */
    private fun open(button: RemoteButton): Boolean {
        if (button.action == RemoteButtons.CONTROLS) return toggleControls()
        // Telling the home changes nothing on the screen. Anything else opens over the panel.
        if (button.action != RemoteButtons.TELL) controls.close()
        if (button.action == RemoteButtons.SCREENSAVER) screensaver.press() else start(button)
        return true
    }

    private fun start(button: RemoteButton) {
        if (button.action == RemoteButtons.HOME) {
            openHome()
            return
        }
        if (button.action == RemoteButtons.ASK) {
            ListenAsk.note(SystemClock.elapsedRealtime())
            bringForward(MainActivity.ACTION_LISTEN)
            return
        }
        if (button.action == RemoteButtons.ALL_APPS) {
            AllAppsAsk.note(SystemClock.elapsedRealtime())
            bringForward(MainActivity.ACTION_ALL_APPS)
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

    /** Brings Lounge to the front to do the button's job that [action] names. */
    private fun bringForward(action: String) {
        val forward = Intent(action).setClass(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        runCatching { startActivity(forward) }.onFailure { Log.w(TAG, "a button did not bring Lounge forward for $action", it) }
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) = Unit

    override fun onInterrupt() = Unit

    override fun onUnbind(intent: Intent?): Boolean {
        watching?.cancel()
        controls.closeNow()
        (application as LoungeApplication).lastMinute.service = null
        (application as LoungeApplication).alerts.service = null
        homePresses.stop()
        RemoteButtonKeys.serviceOn(null)
        // Turned off by the person, here or in Lounge, the service has already left Android's
        // list. Android dropping it, as for an app force stopped, ends the process instead.
        val list = runCatching { Settings.Secure.getString(contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) }.getOrNull()
        val me = ComponentName(this, RemoteButtonService::class.java)
        // Lounge taking it out of the list to start it again is not the person turning it off.
        if (!RemoteButtonKeys.restarting && !Holds.listed(list, me.flattenToString()) && !Holds.listed(list, me.flattenToShortString())) {
            (application as LoungeApplication).buttonsTurnedOff()
        }
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        RemoteButtonKeys.serviceOn(null)
        homePresses.stop()
        controls.closeNow()
        (application as LoungeApplication).lastMinute.let { if (it.service === this) it.service = null }
        (application as LoungeApplication).alerts.let { if (it.service === this) it.service = null }
        scope.cancel()
        super.onDestroy()
    }

    private companion object {
        const val TAG = "Lounge"
        /** The name the start Lounge was last opened at is kept under. */
        const val OPENED_AT_START = "home_button"
        const val OPEN_AT_START_AFTER_MS = 1_500L
        /** How long the core is waited for before opening Lounge at the start is given up. */
        const val CORE_AT_START_MS = 5_000L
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
