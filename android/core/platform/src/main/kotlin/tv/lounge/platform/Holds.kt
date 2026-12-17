package tv.lounge.platform

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * What Lounge was set up to hold on this TV, noted when each was granted, so a TV where it was
 * never set up is told apart from one where it was set up and lost.
 */
data class HoldsExpected(
    /** Lounge has been seen as the TV's home screen since it was last given back. */
    val home: Boolean = false,
    /** The other home screens Power Setup itself switched off, by package. */
    val homesOff: Set<String> = emptySet(),
    /** Button presses was on and has not been turned off by the person since. */
    val buttons: Boolean = false,
    /** Power Setup has been connected and not forgotten since. */
    val power: Boolean = false,
    /** The home was given back through Power Setup, so Lounge still answering Home for now is not taken as set up. */
    val givenBack: Boolean = false,
)

/** How the TV stands now. */
data class HoldsFound(
    val isHome: Boolean,
    /** Every other home screen Android can pick now, by package. */
    val homesOn: Set<String> = emptySet(),
    /** Button presses is on in Android's Accessibility settings. */
    val buttonsListed: Boolean = false,
    /** Android has the key service running, and it takes keys while it has a job for them. */
    val buttonsRunning: Boolean = false,
    /** A remote button has a new job or the Home button is taken, so Button presses matters. */
    val buttonsNeeded: Boolean = false,
    val powerReady: Boolean = false,
    /** Something in use needs Power Setup, such as Kids mode holding other apps closed. */
    val powerNeeded: Boolean = false,
)

/** Something Lounge was set up to hold and has lost, most important first. */
enum class Lost(val key: String) {
    /** Another home screen answers the Home button. */
    Home("home"),

    /** A home screen Power Setup switched off is on again, while Lounge still answers Home. */
    HomeBackOn("home_back_on"),

    /** Button presses is still on in Android's settings, but Android has not started it. */
    ButtonsStalled("buttons"),

    /** Button presses was turned off by something other than the person. */
    ButtonsOff("buttons"),

    /** Power Setup is not connected while something in use needs it. */
    PowerSetup("power"),
}

/** What one of Power Setup's actions that ran without an error did to the home screens. */
sealed interface HomeRun {
    /** Another home screen was switched off, by package. */
    data class Off(val packageName: String) : HomeRun

    /** Another home screen was switched back on, which gives the home back. */
    data class On(val packageName: String) : HomeRun

    /** Lounge was made the home screen. */
    data object Taken : HomeRun
}

/** How Button presses stands, as Android lists it and as the key service runs. */
enum class ButtonPressesState {
    /** Off in Android's Accessibility settings. */
    Off,

    /** On, and Android has the service running. */
    Running,

    /** On in Android's settings, but Android has not started it, as can happen after an update. */
    Stalled,
}

/** How a loss is put right. */
enum class Repair {
    /** Power Setup runs the command that puts it back. */
    PowerSetup,

    /** Lounge writes Android's setting itself, with the leave Power Setup gave it. */
    OwnSetting,

    /** The person does it on one of Android's screens, told first what to do there. */
    ByHand,
}

/** The decisions of the check on what Lounge holds: what is lost, what to say, and how to put it right. */
object Holds {
    /** What was set up and no longer holds. */
    fun lost(expected: HoldsExpected, found: HoldsFound): List<Lost> = buildList {
        if (expected.home && !found.isHome) {
            add(Lost.Home)
        } else if (homesBackOn(expected, found).isNotEmpty()) {
            add(Lost.HomeBackOn)
        }
        if (expected.buttons && found.buttonsNeeded && !found.buttonsRunning) add(if (found.buttonsListed) Lost.ButtonsStalled else Lost.ButtonsOff)
        if (expected.power && found.powerNeeded && !found.powerReady) add(Lost.PowerSetup)
    }

    /** What Power Setup's action [id], which ran without an error, did to the home screens, or null for nothing. */
    fun homeRun(id: String): HomeRun? = when {
        id == "home" -> HomeRun.Taken
        id.startsWith("home_off_") -> HomeRun.Off(id.removePrefix("home_off_"))
        id.startsWith("home_on_") -> HomeRun.On(id.removePrefix("home_on_"))
        else -> null
    }

    /** How Button presses stands, from whether Android has the service [running] and whether it is [listed] as on. */
    fun buttonPresses(running: Boolean, listed: Boolean): ButtonPressesState = when {
        running -> ButtonPressesState.Running
        listed -> ButtonPressesState.Stalled
        else -> ButtonPressesState.Off
    }

    /** The home screens Power Setup switched off that are on again. */
    fun homesBackOn(expected: HoldsExpected, found: HoldsFound): Set<String> = expected.homesOff intersect found.homesOn

    /**
     * [expected] with what the check found noted: Lounge as the home once it is seen as one, and
     * Power Setup once it is seen connected. Home screens switched off are noted only from what
     * Power Setup itself did, so one the person switches on again is never taken for a loss. After
     * the home was given back, Lounge is noted as the home only once it has stopped being it.
     */
    fun noted(expected: HoldsExpected, isHome: Boolean, powerReady: Boolean): HoldsExpected = when {
        // Given back, Lounge may answer Home until the person picks another; only once it has not is it noted again.
        expected.givenBack -> expected.copy(givenBack = isHome, power = expected.power || powerReady)
        else -> expected.copy(home = expected.home || isHome, power = expected.power || powerReady)
    }

    /**
     * [expected] once the person has dismissed the notice of [lost]: the TV as it is now is taken
     * as their choice, so nothing more is said of it. [backOn] are the home screens on again.
     */
    fun accepted(expected: HoldsExpected, lost: Lost, backOn: Set<String>): HoldsExpected = when (lost) {
        Lost.Home -> expected.copy(home = false, homesOff = emptySet())
        Lost.HomeBackOn -> expected.copy(homesOff = expected.homesOff - backOn)
        Lost.ButtonsStalled, Lost.ButtonsOff -> expected.copy(buttons = false)
        Lost.PowerSetup -> expected.copy(power = false)
    }

    /**
     * Whether Lounge mends [lost] without asking. Only a service still on in Android's settings is
     * started again, since that is what the person chose; one switched off is never switched back on unasked.
     */
    fun mendsItself(lost: Lost, canWriteSettings: Boolean): Boolean = lost == Lost.ButtonsStalled && canWriteSettings

    /** How the press on the Access page puts [lost] right. */
    fun repair(lost: Lost, powerReady: Boolean, canWriteSettings: Boolean): Repair = when {
        lost == Lost.PowerSetup -> Repair.ByHand
        powerReady -> Repair.PowerSetup
        (lost == Lost.ButtonsStalled || lost == Lost.ButtonsOff) && canWriteSettings -> Repair.OwnSetting
        else -> Repair.ByHand
    }

    /** The loss the home's notice speaks of. Power Setup is said on the Access page alone, as what needs it says so too. */
    fun noticed(lost: List<Lost>): Lost? = lost.firstOrNull { it != Lost.PowerSetup }

    /** The id of the home's notice of [key] in [round], as the core names it. */
    fun noticeId(key: String, round: Int): String = "notice:lost:$key:$round"

    /**
     * The notice's round after a check that found [key] lost, or nothing when [key] is null, where
     * the check before found [lastKey], empty for nothing, at [round], or null for none kept. Each
     * new loss starts a new round, so a dismissal only ever covers the notice the person saw.
     */
    fun round(lastKey: String, round: Int?, key: String?, fresh: () -> Int): Int = when {
        // With no round kept, as after the store was lost, the count starts past any the core may hold dismissed.
        round == null -> fresh()
        key != null && key != lastKey -> round + 1
        else -> round
    }

    /** A round to start from where none is kept: the minutes since 1970, which no earlier round reached. */
    fun freshRound(nowMs: Long): Int = (nowMs / 60_000).toInt()

    /**
     * Whether a restart of [component] cut short and noted on the TV's start [markedBoot] is put
     * back at a start in [boot]: only in the same run of the TV and while the person still expects
     * the service. In any other case the note is dropped and the ordinary check asks.
     */
    fun finishesRestart(markedBoot: Long?, boot: Long?, expected: Boolean): Boolean = expected && markedBoot != null && markedBoot == boot

    /** Android's colon-separated list of accessibility services [list] with [component] in it, kept where it was. */
    fun servicesWith(list: String?, component: String): String {
        val now = services(list)
        return (if (component in now) now else now + component).joinToString(":")
    }

    /** [list] without [component], and every other service kept. */
    fun servicesWithout(list: String?, component: String): String = services(list).filter { it != component }.joinToString(":")

    /** Whether [component] is in Android's list of accessibility services [list]. */
    fun listed(list: String?, component: String): Boolean = component in services(list)

    private fun services(list: String?): List<String> = list.orEmpty().takeIf { it != "null" }.orEmpty().split(':').filter { it.isNotBlank() }
}

/**
 * Starts an accessibility service again as Power Setup's command does on a TCL TV: Android's list
 * written without it, a moment's wait, then with it. The writes are made in [scope], so a caller
 * cancelled in between does not stop the second, and one restart waits for another. [note] is
 * told the service before the first write and null once the second is made, so a restart cut
 * short by the process ending can be finished at the next start.
 */
class ServiceRestart(
    private val scope: CoroutineScope,
    private val gapMs: Long = 1_000,
    /** Told true as the first write is made and false once the second has been tried, whatever came of it. */
    private val busy: (Boolean) -> Unit = {},
    private val note: suspend (String?) -> Unit = {},
) {
    private val lock = Mutex()

    /** Restarts [component] through [read] and [write] of the list, and returns whether it is listed after. */
    suspend fun restart(component: String, read: () -> String?, write: (String) -> Unit): Boolean = scope.async {
        lock.withLock {
            withContext(NonCancellable) {
                val before = runCatching { read() }.getOrElse { return@withContext false }
                note(component)
                busy(true)
                if (runCatching { write(Holds.servicesWithout(before, component)) }.isFailure) {
                    busy(false)
                    note(null)
                    return@withContext false
                }
                var putBack = false
                try {
                    delay(gapMs)
                } finally {
                    putBack = runCatching { write(Holds.servicesWith(read(), component)) }.isSuccess
                    busy(false)
                }
                if (putBack) note(null)
                Holds.listed(runCatching { read() }.getOrNull(), component)
            }
        }
    }.await()
}

/** What a press of Home the key service took leads to. */
enum class HomeJob {
    /** Lounge's home, for a press. */
    Lounge,

    /** The TV's own home screen, for a press held for [HomeButton.HOLD_MS]. */
    TvHome,

    /** A screen finding out whether the TV hands Home over is told, and nothing opens. */
    Heard,
}

/**
 * Times each press of Home the key service takes: a hold acts as it reaches [holdMs], while Home
 * is still down, and a shorter press acts as it comes up. [later] runs a block after a delay and
 * returns what cancels it.
 */
class HomePresses(private val holdMs: Long, private val later: (delayMs: Long, block: () -> Unit) -> (() -> Unit), private val act: (HomeJob) -> Unit) {
    private var cancelHold: (() -> Unit)? = null

    /** Home went down [heldMs] ago, as far as the event says. [listening] while a screen is finding out whether Home arrives. */
    fun pressed(heldMs: Long, listening: Boolean) {
        // A press whose release never came is let go, so its hold never fires late.
        stop()
        if (listening) return
        cancelHold = later((holdMs - heldMs).coerceAtLeast(0)) {
            cancelHold = null
            act(HomeJob.TvHome)
        }
    }

    /** Home came up after [heldMs]. */
    fun released(heldMs: Long, listening: Boolean) {
        val pending = cancelHold
        stop()
        when {
            listening -> act(HomeJob.Heard)
            // The hold has already opened the TV's own home.
            pending == null -> Unit
            HomeButton.held(heldMs, holdMs) -> act(HomeJob.TvHome)
            else -> act(HomeJob.Lounge)
        }
    }

    /** Forgets a press under way, as the service stops. */
    fun stop() {
        cancelHold?.invoke()
        cancelHold = null
    }
}

/** How the Home switch stands, for what Lounge may say of it. */
enum class HomeStanding {
    Off,

    /** Lounge is the home screen, so the switch has nothing to do. */
    LoungeIsHome,

    /** On, but Button presses is off, so Home goes to the TV's own home screen. */
    NeedsService,

    /** On, but no press of Home has reached Lounge yet, so it is not known to work on this TV. */
    NotSeen,

    /** On, and Home has reached Lounge on this TV. */
    Works,
}

/** How the try of Home, asked for as the switch is turned on, has gone. */
enum class HomeTrial { Waiting, Works, NotReached }

/** What the Home button does on a TV where Lounge is not the home screen and Button presses takes it. */
object HomeButton {
    /**
     * How long Home is held before it leads to the TV's own home screen. Longer than Android's
     * long press, so a slow press still opens Lounge.
     */
    const val HOLD_MS = 1_000L

    /**
     * How soon after the TV is switched on the key service has to start for it to open Lounge.
     * Later than this, the person may already be using another app.
     */
    const val START_WINDOW_MS = 60_000L

    /**
     * Whether the key service takes Home: only with the switch on, while Lounge is working and
     * another home screen answers Home. A Lounge held back after crashing at every start leaves
     * Home to the TV. [isHome] is asked last, as it reads the package list.
     */
    fun takes(switchOn: Boolean, working: Boolean, isHome: () -> Boolean): Boolean = switchOn && working && !isHome()

    /** Whether a press of Home held for [heldMs] leads to the TV's own home screen rather than to Lounge. */
    fun held(heldMs: Long, holdMs: Long = HOLD_MS): Boolean = heldMs >= holdMs

    /**
     * Whether the key service opens Lounge as the TV starts, once: where it takes Home, when it
     * started within [START_WINDOW_MS] of the TV being switched on, and while no key has reached it
     * since, so it never comes up over something the person has already opened.
     */
    fun opensAtStart(takes: Boolean, startedAfterBootMs: Long, keyArrived: Boolean): Boolean =
        takes && startedAfterBootMs < START_WINDOW_MS && !keyArrived

    /** How the switch stands, from the switch, whether Home was seen, which home answers Home and whether Button presses is running. */
    fun standing(switchOn: Boolean, seen: Boolean, isHome: Boolean, serviceOn: Boolean): HomeStanding = when {
        !switchOn -> HomeStanding.Off
        isHome -> HomeStanding.LoungeIsHome
        !serviceOn -> HomeStanding.NeedsService
        seen -> HomeStanding.Works
        else -> HomeStanding.NotSeen
    }

    /** Whether Home seen on the TV's software [seenOn] still counts: an update of the TV's software may stop Home reaching Lounge. */
    fun stillSeen(seen: Boolean, seenOn: String?, fingerprint: String): Boolean = seen && seenOn == fingerprint

    /**
     * Whether the key service asks Android for keys: while a button has a new job, a screen is
     * listening, or Home is taken where another home screen is known to answer it. The check of
     * what Lounge holds asks the same, so it never takes the service for stopped while it rightly
     * asks for nothing.
     */
    fun wantsKeys(changed: Boolean, listening: Boolean, homeSwitch: Boolean, loungeIsHome: Boolean?, working: Boolean): Boolean =
        changed || listening || (homeSwitch && loungeIsHome == false && working)

    /**
     * How the try has gone: it works once Home reached the screen that asked, or reached Lounge at
     * all; once the person [cameBack] to Lounge without that, it did not reach it.
     */
    fun trial(heard: Boolean, seen: Boolean, cameBack: Boolean): HomeTrial = when {
        heard || seen -> HomeTrial.Works
        cameBack -> HomeTrial.NotReached
        else -> HomeTrial.Waiting
    }
}
