package tv.lounge.platform

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import androidx.annotation.RequiresApi
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Counts the starts in a row that ended in a crash before Lounge had settled, so a build that
 * closes by itself at every start is not started again without end. The count is kept in [file]
 * and holds for [build] alone, and a start the TV itself was restarted after is not counted.
 * Where Android cannot say how a process ended, [crashedSince] is null and an early end counts
 * only when the next start follows it soon and the home was not [left] when it came.
 */
class StartGuard(
    private val file: File,
    private val build: Long,
    private val boot: Long,
    private val limit: Int = LIMIT,
    private val now: () -> Long = System::currentTimeMillis,
    private val crashedSince: ((startedAtMs: Long) -> Boolean)? = null,
) {
    private class Unsettled(val boot: Long, val starts: Int, val startedAtMs: Long, val left: Boolean)

    /** Set once an error nobody caught is ending the process. */
    private var crashing = false

    /** Counts this start and returns true, or returns false when the last [limit] starts all ended early. */
    fun begin(): Boolean {
        val at = now()
        val last = unsettled()
        val early = when {
            // Android ends an app that is out of sight when it wants the memory. That is no crash.
            last == null || last.left -> 0
            // A held build stays held until a start of it settles, whatever ended the process since.
            last.starts >= limit -> return false
            last.boot != boot -> 0
            crashedSince?.invoke(last.startedAtMs) ?: (at - last.startedAtMs in 0..RESTARTED_SOON_MS) -> last.starts
            else -> 0
        }
        // The count has to be in the file before anything that could end the process.
        runCatching { file.writeText("$build $boot ${early + 1} $at") }
        return true
    }

    /**
     * Notes whether the home is out of sight after it was drawn, for a start that has not settled yet.
     * Does nothing where Android says how a process ended.
     */
    @Synchronized
    fun left(away: Boolean) {
        if (crashedSince != null || crashing) return
        val last = unsettled() ?: return
        if (last.left == away) return
        val start = "$build ${last.boot} ${last.starts} ${last.startedAtMs}"
        runCatching { file.writeText(if (away) "$start 1" else start) }
    }

    /**
     * An error is about to end the process. Android may show a dialog before it does, so nothing
     * after this makes the start a good one. Does nothing where Android says how a process ended.
     */
    @Synchronized
    fun crashed() {
        if (crashedSince != null) return
        left(false)
        crashing = true
    }

    /**
     * The person had a held build start after all. It is no longer held: an early end that is no
     * crash is not counted, and a crash leaves it one more start before it is held again.
     */
    @Synchronized
    fun triedAgain() {
        runCatching { file.writeText("$build $boot ${limit - 1} ${now()}") }
    }

    /** Lounge has run long enough to count as started, so the next start counts from nothing. */
    @Synchronized
    fun settled() {
        if (!crashing) file.delete()
    }

    /** What the file says of this build's last start, or null when that start settled. */
    private fun unsettled(): Unsettled? = runCatching {
        val words = file.readText().trim().split(' ').map { it.toLong() }
        if (words.size in 4..5 && words[0] == build) Unsettled(words[1], words[2].toInt(), words[3], left = words.size == 5) else null
    }.getOrNull()

    companion object {
        const val LIMIT = 3
        /** How long a start has to last to count as settled. Longer than the updater waits before its first look. */
        const val SETTLED_AFTER_MS = 60_000L
        /** A start this soon after the one before is taken for Android starting Lounge again after a crash. */
        const val RESTARTED_SOON_MS = 120_000L

        fun file(context: Context): File = File(context.noBackupFilesDir, "start-guard")

        /** Called before Lounge ends its own process on purpose, so that end is not taken for a crash. */
        fun settled(context: Context) {
            file(context).delete()
        }
    }
}

/**
 * Tells [guard] when the home is left and when it is back. Leaving counts only once the process
 * has outlived it by [settleMs], so a crash brought on by leaving is still taken for one.
 */
class HomeLeft(private val scope: CoroutineScope, private val guard: StartGuard, private val settleMs: Long = SETTLE_MS) {
    private var telling: Job? = null

    /** The drawn home went out of sight. Call on the main thread. */
    fun left() = tell(true)

    /** The home is on screen again. Call on the main thread. */
    fun back() {
        if (telling != null) tell(false)
    }

    private fun tell(away: Boolean) {
        val before = telling
        telling = scope.launch {
            before?.cancelAndJoin()
            if (away) delay(settleMs)
            guard.left(away)
        }
    }

    private companion object {
        /** Longer than stopping the home takes, and short enough to come before Android wants the memory for the app that opened. */
        const val SETTLE_MS = 3_000L
    }
}

/** How this app's last process ended. Kept in a class of its own, so an Android without the answer never loads it. */
@RequiresApi(30)
object LastExit {
    private const val SIGKILL = 9

    /** Whether the process started at [startedAtMs] ended in a crash. */
    fun crashedSince(context: Context, startedAtMs: Long): Boolean = runCatching {
        val last = context.getSystemService(ActivityManager::class.java)
            .getHistoricalProcessExitReasons(context.packageName, 0, 1).firstOrNull()
        crashed(last?.reason, last?.status ?: 0, last?.timestamp ?: 0L, startedAtMs)
    }.getOrDefault(true)

    /**
     * Whether the end Android last recorded, for [reason] at [endedAtMs], is a crash of the process
     * started at [startedAtMs]. With no record of that process, the end counts as one.
     */
    internal fun crashed(reason: Int?, status: Int, endedAtMs: Long, startedAtMs: Long): Boolean = when {
        reason == null || endedAtMs < startedAtMs -> true
        reason == ApplicationExitInfo.REASON_CRASH || reason == ApplicationExitInfo.REASON_CRASH_NATIVE -> true
        reason == ApplicationExitInfo.REASON_ANR || reason == ApplicationExitInfo.REASON_INITIALIZATION_FAILURE -> true
        // Android ends a process it wants gone with SIGKILL; any other signal is a fault.
        reason == ApplicationExitInfo.REASON_SIGNALED -> status != SIGKILL
        else -> false
    }
}
