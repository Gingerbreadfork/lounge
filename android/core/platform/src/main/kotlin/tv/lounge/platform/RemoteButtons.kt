package tv.lounge.platform

import android.view.KeyEvent
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** A key as a remote sends it. A scan code of zero is one the TV did not pass on. */
data class RemoteKey(val keyCode: Int, val scanCode: Int) {
    /**
     * Whether [other] is the same button. Two buttons can share a key code and differ only by
     * scan code, so the scan codes decide where both have one.
     */
    fun sameButton(other: RemoteKey): Boolean = when {
        keyCode != other.keyCode -> false
        keyCode == KeyEvent.KEYCODE_UNKNOWN -> scanCode != 0 && scanCode == other.scanCode
        else -> scanCode == other.scanCode || scanCode == 0 || other.scanCode == 0
    }

    /** Whether the button keeps its own job whatever is asked: moving, choosing, going back and home, volume and power. */
    val fixed: Boolean get() = keyCode in FIXED || (keyCode == KeyEvent.KEYCODE_UNKNOWN && scanCode == 0)

    private companion object {
        val FIXED = setOf(
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
            KeyEvent.KEYCODE_DPAD_UP_LEFT, KeyEvent.KEYCODE_DPAD_UP_RIGHT, KeyEvent.KEYCODE_DPAD_DOWN_LEFT, KeyEvent.KEYCODE_DPAD_DOWN_RIGHT,
            KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER,
            KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_BUTTON_B, KeyEvent.KEYCODE_BUTTON_SELECT,
            KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE, KeyEvent.KEYCODE_HOME,
            KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN, KeyEvent.KEYCODE_VOLUME_MUTE, KeyEvent.KEYCODE_MUTE,
            KeyEvent.KEYCODE_POWER, KeyEvent.KEYCODE_TV_POWER, KeyEvent.KEYCODE_STB_POWER, KeyEvent.KEYCODE_AVR_POWER,
            KeyEvent.KEYCODE_SLEEP, KeyEvent.KEYCODE_SOFT_SLEEP, KeyEvent.KEYCODE_WAKEUP,
        )
    }
}

/** A remote button given a new job: the tile action it opens, and the title that was chosen under. */
data class RemoteButton(val key: RemoteKey, val action: String, val title: String)

/** The buttons given new jobs, as a list and as the one stored value they are kept in. */
object RemoteButtons {
    /** The action of a button that opens Lounge's home screen. */
    const val HOME = "home"

    /** The action of a button that opens Lounge's screen of every app. */
    const val ALL_APPS = "allapps"

    /** The action of a button that starts Lounge listening, for Ask AI or for voice search. */
    const val ASK = "ask"

    /** The action of a button that tells an address in the home it was pressed, for an automation there. */
    const val TELL = "tell"

    /** The action of a button that opens the TV controls beside whatever is playing, and closes them again. */
    const val CONTROLS = "controls"

    /** The action of a button that starts the screensaver, and ends it again. */
    const val SCREENSAVER = "screensaver"

    /**
     * Whether a button given to All apps opens them as things stand. [ready] says the home has
     * been read and [kids] that Kids mode is on, which has no such screen.
     */
    fun opensAllApps(ready: Boolean, kids: Boolean): Boolean = ready && !kids

    /** Most buttons kept. A remote has fewer to spare. */
    const val MOST = 24

    /** [buttons] with [button] in place of whatever its key did before. */
    fun with(buttons: List<RemoteButton>, button: RemoteButton): List<RemoteButton> =
        (without(buttons, button.key) + button).takeLast(MOST)

    /** [buttons] with [key] back to its own job. */
    fun without(buttons: List<RemoteButton>, key: RemoteKey): List<RemoteButton> = buttons.filterNot { it.key.sameButton(key) }

    /** The job [key] has been given, or null for a button left alone. */
    fun find(buttons: List<RemoteButton>, key: RemoteKey): RemoteButton? = buttons.firstOrNull { it.key.sameButton(key) }

    /** One button to a line: key code, scan code, action and title, with tabs between. */
    fun encode(buttons: List<RemoteButton>): String = buttons.joinToString("\n") { b ->
        listOf(b.key.keyCode.toString(), b.key.scanCode.toString(), b.action.oneLine(), b.title.oneLine()).joinToString("\t")
    }

    /** The buttons in [stored]. A line that does not read as one is passed over. */
    fun decode(stored: String?): List<RemoteButton> = stored.orEmpty().lineSequence().mapNotNull { line ->
        val parts = line.split('\t')
        val keyCode = parts.getOrNull(0)?.toIntOrNull() ?: return@mapNotNull null
        val scanCode = parts.getOrNull(1)?.toIntOrNull() ?: return@mapNotNull null
        val action = parts.getOrNull(2)?.takeIf { it.isNotEmpty() } ?: return@mapNotNull null
        RemoteButton(RemoteKey(keyCode, scanCode), action, parts.getOrNull(3).orEmpty()).takeIf { !it.key.fixed }
    }.toList().takeLast(MOST)

    private fun String.oneLine() = replace('\t', ' ').replace('\n', ' ').replace('\r', ' ')
}

/** What a button given to the TV controls does as things stand. */
enum class ControlsButton {
    /** What the button was made for. */
    OwnJob,
    /** The home's own TV controls sheet. */
    HomeSheet,
    /** The panel over whatever is on the screen. */
    Panel;

    companion object {
        /**
         * [ready] says the home has been read, [kids] that Kids mode is on, and [watched] that the TV is
         * awake and off its screensaver. On a TV whose home [hasSheet], the sheet opens [inFront], and
         * [shown] says whether Settings leaves the TV controls on.
         */
        fun now(ready: Boolean, kids: Boolean, watched: Boolean, hasSheet: Boolean, shown: Boolean, inFront: Boolean): ControlsButton = when {
            !ready || kids || !watched || (hasSheet && !shown) -> OwnJob
            inFront && hasSheet -> HomeSheet
            else -> Panel
        }
    }
}

/** What a button given to the screensaver does as things stand. */
enum class ScreensaverButton {
    /** What the button was made for. */
    OwnJob,
    Start,
    End;

    companion object {
        /**
         * [awake] says the TV is on, [ours] that Lounge's screensaver is over the app in front,
         * [showing] that the TV's own is up, and [canEnd] that Lounge can end that one. One it
         * cannot end is ended by the button's own press, as by any other.
         */
        fun now(awake: Boolean, ours: Boolean, showing: Boolean, canEnd: Boolean): ScreensaverButton = when {
            !awake -> OwnJob
            ours -> End
            showing -> if (canEnd) End else OwnJob
            else -> Start
        }
    }
}

/** What the key service does with one key event. */
sealed interface Press {
    /** The key goes on to the app in front. */
    data object Passed : Press

    /** The key stops here and nothing more comes of it: a repeat of a press already taken. */
    data object Taken : Press

    /** The key stops here on its way down, at the start of a press that is taken whole. */
    data class Pressed(val key: RemoteKey) : Press

    /** The key stops here on its way up, at the end of a press that was taken. */
    data class Released(val key: RemoteKey) : Press
}

/**
 * Follows each key down and up for the key service. A press that is taken on its way down is
 * taken until it comes up, so the app in front never sees half of one.
 */
class ButtonPresses {
    private val held = HashMap<RemoteKey, Long>()

    /**
     * What to do with [key] going [down] in the press that began at [downTime]. [wanted] says
     * whether a new press of it is one to take. A button that keeps its own job is never asked
     * about. Android stops waiting for an answer after half a second and hands the key to the
     * app in front, so a press answered [late] is left to that app.
     */
    fun onKey(key: RemoteKey, down: Boolean, downTime: Long, late: Boolean = false, wanted: (RemoteKey) -> Boolean): Press =
        follow(key, down, downTime) { late || key.fixed || !wanted(key) }

    /**
     * As [onKey] for the Home button, which keeps its own job unless [takes] says the Home switch
     * takes it. A press taken is taken whole, held or not, so the TV never sees half of one.
     */
    fun onHome(key: RemoteKey, down: Boolean, downTime: Long, late: Boolean = false, takes: () -> Boolean): Press =
        follow(key, down, downTime) { late || !takes() }

    /** Leaves the rest of a press just taken to the app in front, because its job could not be done. */
    fun giveBack(key: RemoteKey) {
        held.remove(key)
    }

    private inline fun follow(key: RemoteKey, down: Boolean, downTime: Long, passes: () -> Boolean): Press {
        if (!down) return if (held.remove(key) != null) Press.Released(key) else Press.Passed
        // A remote that repeats by itself sends the same press down again and again.
        if (held[key] == downTime) return Press.Taken
        if (passes()) {
            held.remove(key)
            return Press.Passed
        }
        held[key] = downTime
        return Press.Pressed(key)
    }

    companion object {
        /** How long after a key was sent its answer still counts, short of the half second Android waits. */
        const val IN_TIME_MS = 400L
    }
}

/** Where the key service and the home meet, in the process they share. */
object RemoteButtonKeys {
    private val running = MutableStateFlow(false)
    private val taking = MutableStateFlow(false)
    private val asking = MutableStateFlow<((RemoteKey) -> Unit)?>(null)
    private val askingHome = MutableStateFlow<(() -> Unit)?>(null)
    private val answersHome = MutableStateFlow<Boolean?>(null)

    /** Whether Android has the key service running, which it does for as long as the person allows it. */
    val on: StateFlow<Boolean> = running.asStateFlow()

    /** Whether the key service has asked Android for the keys, which it does only while it has a job for them. */
    val filtering: StateFlow<Boolean> = taking.asStateFlow()

    /** Who is to be told of each button pressed, in place of the button doing its job. */
    val listener: StateFlow<((RemoteKey) -> Unit)?> = asking.asStateFlow()

    /** Who is to be told that Home reached the key service, in place of it opening Lounge, to find out whether the TV hands it over. */
    val homeListener: StateFlow<(() -> Unit)?> = askingHome.asStateFlow()

    /** Whether Lounge is the TV's home screen as last read, or null before anything has read it. The key service takes Home only while it is not. */
    val loungeIsHome: StateFlow<Boolean?> = answersHome.asStateFlow()

    /** Called by whatever has just read which home screen answers Home. */
    fun noteHome(isHome: Boolean) {
        answersHome.value = isHome
    }

    @Volatile private var stop: (() -> Unit)? = null

    /** Set while Lounge itself takes the key service out of Android's list and puts it back, so its going is not taken for the person's. */
    @Volatile var restarting: Boolean = false

    /** Called by the key service as Android starts it, with the way to turn itself off, and with null as it stops. */
    fun serviceOn(turnOff: (() -> Unit)?) {
        stop = turnOff
        running.value = turnOff != null
        if (turnOff == null) taking.value = false
    }

    /** Called by the key service as it asks Android for the keys or gives them back. */
    fun serviceFiltering(on: Boolean) {
        taking.value = on
    }

    /** Has the key service tell [heard] of a press of Home until [stopListeningForHome]. */
    fun listenForHome(heard: () -> Unit) {
        askingHome.value = heard
    }

    /** Ends what [listenForHome] began, if [heard] is still the one listening. */
    fun stopListeningForHome(heard: () -> Unit) {
        askingHome.compareAndSet(heard, null)
    }

    /** Turns the key service off, as the person could under Accessibility. Buttons do their own jobs again. */
    fun turnOff() {
        stop?.invoke()
    }

    /** Hands every button pressed to [heard] until [stopListening], so a screen can ask which button is meant. */
    fun listen(heard: (RemoteKey) -> Unit) {
        asking.value = heard
    }

    /** Ends what [listen] began, if [heard] is still the one listening. */
    fun stopListening(heard: (RemoteKey) -> Unit) {
        asking.compareAndSet(heard, null)
    }
}
