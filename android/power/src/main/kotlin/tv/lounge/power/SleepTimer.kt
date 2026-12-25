package tv.lounge.power

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Turns everything off at a time the person chose, unless the screen is turned off by hand first.
 * The time is kept on disk, so a timer outlives the process: an alarm brings it back, though
 * Android may deliver that one late. A timer set in this process runs by time passed, so setting
 * the TV's clock neither shortens nor lengthens it, and one picked up from disk goes by the clock.
 */
class SleepTimer(
    private val context: Context,
    private val clock: () -> Long = System::currentTimeMillis,
    /** Milliseconds since the TV started, which setting the clock does not move. */
    private val elapsed: () -> Long = SystemClock::elapsedRealtime,
    private val screenOn: () -> Boolean = { context.getSystemService(PowerManager::class.java)?.isInteractive != false },
    /** Turns everything off, and says whether the command for it ran. */
    private val turnOff: suspend () -> Boolean,
) {
    private val store by lazy { context.getSharedPreferences("sleep_timer", Context.MODE_PRIVATE) }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var waiting: Job? = null
    /** When the timer this process armed ends, by [elapsed]. Null with no timer. */
    private var endsElapsed: Long? = null
    /** Whether the timer was picked up from disk, where only the clock says how long it has left. */
    private var restored = false
    private var watching = false
    private val watcher = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent?) {
            if (intent?.action == Intent.ACTION_TIME_CHANGED) followClock() else cancel()
        }
    }
    private val _endsAt = MutableStateFlow<Long?>(null)

    /** When everything turns off, in wall-clock milliseconds, or null while no timer runs. */
    val endsAt: StateFlow<Long?> = _endsAt.asStateFlow()
    private val _lastMinute = MutableStateFlow(false)

    /** Whether everything turns off within the minute, for whoever is still watching to be told. */
    val lastMinute: StateFlow<Boolean> = _lastMinute.asStateFlow()
    private val _failed = MutableStateFlow(false)

    /** Whether the timer last ran out and the TV stayed on. Kept on disk until the timer is used again. */
    val failed: StateFlow<Boolean> = _failed.asStateFlow()

    /** Picks up a timer set before the process last ended, unless its time passed while the TV was off. */
    @Synchronized
    fun restore() {
        _failed.value = store.getBoolean(FAILED, false)
        val at = store.getLong(KEY, 0L)
        when {
            at == 0L -> Unit
            at < clock() - LATE_MS -> cancel()
            else -> arm(at, at - LAST_MINUTE_MS, fromDisk = true)
        }
    }

    fun set(minutes: Int) = setIn(minutes * 60_000L)

    /** Sets the timer to end in [ms]. */
    @Synchronized
    internal fun setIn(ms: Long) {
        val now = clock()
        val at = now + ms
        store.edit().putLong(KEY, at).remove(FAILED).apply()
        _failed.value = false
        arm(at, lastMinuteFrom(now, at), fromDisk = false)
    }

    @Synchronized
    fun cancel() {
        store.edit().remove(KEY).remove(FAILED).apply()
        _failed.value = false
        disarm()
    }

    @Synchronized
    private fun arm(at: Long, tellAt: Long?, fromDisk: Boolean) {
        disarm()
        val ends = elapsed() + at - clock()
        endsElapsed = ends
        restored = fromDisk
        _endsAt.value = at
        waiting = scope.launch {
            if (tellAt != null) {
                delay((ends - (at - tellAt) - elapsed()).coerceAtLeast(0L))
                tell(ends)
            }
            delay((ends - elapsed()).coerceAtLeast(0L))
            withContext(NonCancellable) { fireIfDue() }
        }
        setAlarm(at)
        watch(true)
    }

    private fun setAlarm(at: Long) {
        runCatching { alarms()?.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, alarm()) }
    }

    /** Notes that the timer which [ends] then is in its last minute, unless it has been set again or taken back since. */
    @Synchronized
    private fun tell(ends: Long) {
        if (endsElapsed == ends) _lastMinute.value = true
    }

    /**
     * Moves the time the timer shows, keeps and has its alarm at to where its end now falls by
     * the clock. Called when the clock has been set, which leaves the time still to run as it was.
     * A timer picked up from disk is read from there again, since its time to run came from the clock.
     */
    @Synchronized
    private fun followClock() {
        val ends = endsElapsed ?: return
        val was = _endsAt.value ?: return
        val at = clock() + ends - elapsed()
        if (kotlin.math.abs(at - was) <= EARLY_MS) return
        if (restored) return restore()
        store.edit().putLong(KEY, at).apply()
        _endsAt.value = at
        setAlarm(at)
    }

    /** Listens, while a timer runs, for the screen going off and for the clock being set. */
    private fun watch(on: Boolean) {
        if (on == watching) return
        watching = on
        runCatching {
            if (on) {
                val heard = IntentFilter(Intent.ACTION_SCREEN_OFF).apply { addAction(Intent.ACTION_TIME_CHANGED) }
                ContextCompat.registerReceiver(context, watcher, heard, ContextCompat.RECEIVER_NOT_EXPORTED)
            } else {
                context.unregisterReceiver(watcher)
            }
        }
    }

    @Synchronized
    private fun disarm() {
        waiting?.cancel()
        waiting = null
        endsElapsed = null
        _endsAt.value = null
        _lastMinute.value = false
        runCatching { alarms()?.cancel(alarm()) }
        watch(false)
    }

    /**
     * Turns everything off if the timer has run out and has not already done so. A timer found
     * long past its time, or with the screen already off, is dropped and turns nothing off. One
     * set in this process is judged by time passed, and any other by the clock.
     */
    suspend fun fireIfDue() {
        val due = synchronized(this) {
            val at = store.getLong(KEY, 0L)
            // How long the timer still has, which is negative once it has run out.
            val left = endsElapsed?.takeUnless { restored }?.let { it - elapsed() } ?: (at - clock())
            if (at == 0L) {
                false
            } else if (left > EARLY_MS) {
                // An alarm or a wait timed by a clock that has since been set comes early, and is set again.
                followClock()
                false
            } else {
                store.edit().remove(KEY).apply()
                endsElapsed = null
                _endsAt.value = null
                _lastMinute.value = false
                waiting = null
                runCatching { alarms()?.cancel(alarm()) }
                watch(false)
                left >= -LATE_MS && screenOn()
            }
        }
        if (!due) return
        val ran = runCatching { turnOff() }.onFailure { android.util.Log.w("Lounge", "sleep timer: could not turn off", it) }.getOrDefault(false)
        if (!ran) noteFailed() else scope.launch { if (!wentOff()) noteFailed() }
    }

    /** Whether the screen goes off soon after the command for it, seen even if someone turns it on again at once. */
    private suspend fun wentOff(): Boolean = withTimeoutOrNull(GOES_OFF_WITHIN_MS) {
        while (screenOn()) delay(250)
        true
    } == true

    /** Keeps word that the TV stayed on, unless the timer has been set again meanwhile. */
    @Synchronized
    private fun noteFailed() {
        if (_endsAt.value != null) return
        store.edit().putBoolean(FAILED, true).apply()
        _failed.value = true
    }

    private fun alarms(): AlarmManager? = context.getSystemService(AlarmManager::class.java)

    private fun alarm(): PendingIntent =
        PendingIntent.getBroadcast(context, 0, Intent(context, SleepTimerReceiver::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    private companion object {
        const val KEY = "ends_at"
        /** Set while the timer last ran out without turning the TV off. */
        const val FAILED = "failed"
        /** An alarm a moment early still counts as the timer running out. */
        const val EARLY_MS = 5_000L
        /** Later than this, the TV has been off and on again since, and the timer no longer stands. */
        const val LATE_MS = 60_000L
        /** How long the TV is given to go off once told to. */
        const val GOES_OFF_WITHIN_MS = 10_000L
    }
}

private const val LAST_MINUTE_MS = 60_000L

/** When whoever is watching is told that a timer set [now] ends [at], or null for one so short that it would be at once. */
internal fun lastMinuteFrom(now: Long, at: Long): Long? = (at - LAST_MINUTE_MS).takeIf { it - now >= LAST_MINUTE_MS }

/** What holds the app's one [PowerSetup], so a receiver can reach it. The application implements it. */
interface PowerSetupOwner {
    val power: PowerSetup
}

/** The alarm behind [SleepTimer], for when the process had ended before the timer did. */
class SleepTimerReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        val timer = (context.applicationContext as? PowerSetupOwner)?.power?.sleepTimer ?: return
        val pending = goAsync()
        CoroutineScope(Dispatchers.Default).launch {
            try {
                timer.fireIfDue()
            } finally {
                pending.finish()
            }
        }
    }
}

/**
 * The time a press moves the timer to, in minutes, and 0 for off. [left] is what remains now, or
 * null with no timer. Forward goes to the next longer time and then off, back to the next shorter.
 */
fun sleepStep(left: Int?, forward: Boolean): Int {
    val steps = listOf(15, 30, 45, 60, 90, 120)
    val now = left ?: 0
    return if (forward) {
        steps.firstOrNull { it > now } ?: 0
    } else {
        if (left == null) steps.last() else steps.lastOrNull { it < now } ?: 0
    }
}
