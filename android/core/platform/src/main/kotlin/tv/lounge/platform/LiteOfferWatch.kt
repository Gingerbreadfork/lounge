package tv.lounge.platform

import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.view.FrameMetrics
import android.view.Window
import androidx.profileinstaller.ProfileVerifier
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import tv.lounge.core.CoreClient
import java.time.LocalDate

/**
 * Times the home's frames after key presses while Lounge is in front, keeps a count for each
 * day, and raises the offer of Lite mode when [LiteOffer] says it is due. Frames are read on a
 * thread of their own, and only while the offer could still come and Lounge runs compiled and settled.
 */
class LiteOfferWatch(
    private val context: Context,
    private val prefs: Prefs,
    /** Whether Automatic has Lite mode on for this TV. */
    private val autoLite: Boolean,
    /** When the process started, on the uptime clock. */
    startedUptimeMs: Long,
    private val core: () -> CoreClient?,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Mutex()
    private val main = Handler(Looper.getMainLooper())
    private val startedNs = startedUptimeMs * 1_000_000L

    @Volatile private var keyNs: Long? = null
    @Volatile private var countsFromNs = Long.MAX_VALUE
    @Volatile private var intervalNs = 16_666_667L

    // Read and written on the frames thread alone.
    private var frames = 0
    private var slow = 0
    private var savedNs = System.nanoTime()

    // Read and written on the main thread alone.
    private var window: Window? = null
    private var listeningTo: Window? = null
    private var wanted = false

    /** When this copy of Lounge was installed or updated, or null when Android will not say. */
    private val installed: Long? by lazy {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime }.getOrNull()
    }

    private val fingerprint: String = Build.FINGERPRINT.orEmpty()

    /** What the days are counted under; days from another install of Lounge or build of the system are let go. */
    private val epoch: String by lazy { LiteOffer.epoch(installed ?: 0L, fingerprint) }

    /** Whether Android has compiled this run of Lounge, read once since the code a process runs does not change under it. */
    private val compiled: Boolean by lazy {
        runCatching { ProfileVerifier.writeProfileVerification(context) }
            .map { LiteOffer.compiled(it.profileInstallResultCode, it.isCompiledWithProfile) }
            .getOrDefault(false)
    }

    private val listener = Window.OnFrameMetricsAvailableListener { _, metrics, _ ->
        val at = metrics.getMetric(FrameMetrics.INTENDED_VSYNC_TIMESTAMP)
        if (LiteOffer.counted(at, keyNs, countsFromNs)) {
            frames++
            if (LiteOffer.slow(metrics.getMetric(FrameMetrics.TOTAL_DURATION), intervalNs)) slow++
            if (LiteOffer.saveDue(at, savedNs)) save()
        }
    }

    /** A key went down in Lounge's window. */
    fun keyPressed() {
        keyNs = System.nanoTime()
    }

    /** Lounge is in front in [window]; called on the main thread. */
    fun front(window: Window) {
        val now = System.nanoTime()
        countsFromNs = LiteOffer.countsFrom(startedNs, now, now, SystemClock.elapsedRealtimeNanos())
        keyNs = null
        window.decorView.display?.refreshRate?.takeIf { it > 1f }?.let { intervalNs = (1_000_000_000L / it).toLong() }
        this.window = window
        listen()
        scope.launch { check() }
    }

    /** Lounge has left the front; called on the main thread. What was counted is kept. */
    fun away() {
        val was = listeningTo
        window = null
        listen()
        if (was != null) framesThread().post { save() }
    }

    /** Saves the day's count so far, on the frames thread, and checks whether the offer is due. */
    private fun save() {
        val counted = frames
        val slowOnes = slow
        frames = 0
        slow = 0
        savedNs = System.nanoTime()
        if (counted == 0) return
        scope.launch {
            prefs.addLiteFrames(LocalDate.now().toEpochDay(), counted, slowOnes, epoch)
            check()
        }
    }

    /** Sets the notice as the answer and the days say, and watches frames only while the offer could still come. */
    suspend fun check() = withContext(Dispatchers.IO) {
        lock.withLock {
            val client = core() ?: return@withLock
            val setting = prefs.liteMode.first()
            // A read that fails shows nothing this time and notes nothing.
            val dismissed = runCatching { client.liteOfferAnswered() }.getOrNull()
            if (dismissed == null) {
                runCatching { client.setLiteOffer(false) }
                return@withLock
            }
            val noted = prefs.liteOfferAnswered()
            val answered = LiteOffer.answered(noted, setting, dismissed)
            if (answered && !noted) prefs.setLiteOfferAnswered()
            val due = LiteOffer.due(prefs.liteDays(epoch), LocalDate.now().toEpochDay(), setting, autoLite, answered)
            runCatching { client.setLiteOffer(due) }
            val now = System.currentTimeMillis()
            val systemSeen = prefs.liteSystemSeen(fingerprint, now)
            val settled = installed?.let { LiteOffer.settled(now, it, systemSeen) } ?: false
            val watch = LiteOffer.watching(setting, autoLite, answered, compiled, settled)
            main.post {
                wanted = watch
                listen()
            }
        }
    }

    /** Listens for frames while Lounge is in front and the offer could still come. */
    private fun listen() {
        val target = window.takeIf { wanted }
        if (target === listeningTo) return
        listeningTo?.let { old -> runCatching { old.removeOnFrameMetricsAvailableListener(listener) } }
        listeningTo = target?.takeIf { runCatching { it.addOnFrameMetricsAvailableListener(listener, framesThread()) }.isSuccess }
    }

    private companion object {
        private var handler: Handler? = null

        /** The one thread frame timings arrive on, started when first wanted. */
        @Synchronized
        fun framesThread(): Handler = handler ?: Handler(HandlerThread("lounge-frames").apply { start() }.looper).also { handler = it }
    }
}
