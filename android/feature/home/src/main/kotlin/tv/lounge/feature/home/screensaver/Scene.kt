package tv.lounge.feature.home.screensaver

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.hardware.HardwareBuffer
import android.hardware.SyncFence
import android.media.Image
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.view.Choreographer
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.annotation.RequiresApi
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import java.nio.ByteOrder
import java.util.Calendar
import kotlin.math.ceil
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.android.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlin.coroutines.resume
import tv.lounge.design.LoungeColors
import tv.lounge.design.NoiseTexture
import tv.lounge.platform.PanelSize
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.tv.starts

private const val TAG = "Lounge"
internal const val WINDOW = 45
internal const val SETTLE_MS = 2_500L
/**
 * Nothing is measured until the app has run this long: its own start keeps the GPU busy, and a
 * step down taken then would be remembered.
 */
private const val WARM_MS = 15_000L
/** Frames this slow, three in a row, mean no step down will save the scene, so it ends at once. */
internal const val HOPELESS_MS = 500f
/** Frames in a row at more than twice their interval before a step is taken without waiting for a window. */
internal const val STALLED_FRAMES = 6
/** A try at a better rung waits for twice as many starts after each one that fails, up to this many doublings. */
private const val MAX_FAILS = 6
/** A try at a better rung is kept only if it holds within this share of the budget, so it is not kept on the edge. */
private const val TRY_MARGIN = 0.85f
/** How long a live frame waits for the surface to take its rung's size before its scene is drawn at the rung's size and scaled. */
private const val UNSIZED_MS = 1_000L
/** Why a scene whose frames cannot be timed gives way. It reads as too heavy, so the home tries it again later. */
private const val UNTIMED = "its frames cannot be timed, so it is taken as too heavy for now"
/** Drawing time between measures of a live scene, which go through the buffered path. */
internal const val REMEASURE_MS = 120_000L
/** How long before its settle ends a measure starts drawing through the buffered path, so the path is warm when timing starts. */
internal const val LEAD_MS = 500L
/** Drawing time after a measure in which posts that fall behind do not start another, since the scene was just found to hold. */
internal const val QUIET_MS = 20_000L
/** Frames with detail from one timed by the GPU to the next, since timing one costs a little. */
private const val MARK_EVERY = 5
/** Late time, in intervals, that posts in a row may add up before a measure starts at once. */
internal const val LATE_INTERVALS = 2f
/** Bumped when the renderer changes what a frame costs, so remembered steps start over. */
private const val RENDERER = 8
/** The same for the live background, whose frames are drawn differently. */
private const val LIVE_RENDERER = 8

/**
 * One size and rate a scene can be drawn at: the scene's own pixels, the buffer the finish fills,
 * and the interval between frames. With [detail] the scene is drawn again at the buffer's size
 * wherever the scaled-up one would look soft or stepped, as at edges and points of light.
 */
internal data class SceneRung(val sceneWidth: Int, val sceneHeight: Int, val outWidth: Int, val outHeight: Int, val frameMs: Long, val detail: Boolean = false) {
    val fps: Int get() = (1000L / frameMs).toInt()
}

/**
 * The steps a scene takes as it proves too heavy, best first: the frame rate drops before the
 * picture shrinks. A scene new to this TV starts at [base]; the rungs before it are only reached
 * by holding them. [budgetMs] is what a frame may cost at 30 frames a second. On a [direct] ladder a
 * rung without detail is drawn within the finish's own pass, so its scene must be its output's size.
 */
internal class SceneLadder(val use: String, val rungs: List<SceneRung>, val base: Int, val budgetMs: Float, val remembersUnusable: Boolean, val direct: Boolean = false) {
    fun budget(rung: SceneRung): Float = budgetMs * rung.frameMs / 33f

    companion object {
        private val RATES = listOf(33L, 50L)

        private fun rungs(sizes: List<IntArray>): List<SceneRung> = sizes.flatMap { s -> RATES.map { SceneRung(s[0], s[1], s[2], s[3], it) } }

        /** The scene small, with its detail drawn at [width] by [height]. */
        private fun detailed(width: Int, height: Int): List<SceneRung> {
            val d = if (height > 1080) 4 else if (height > 720) 3 else 2
            return RATES.map { SceneRung(part(width, d), part(height, d), width, height, it, detail = true) }
        }

        private fun part(of: Int, divisor: Int): Int = ceil(of / divisor.toFloat()).toInt().coerceAtLeast(1)

        /**
         * The screensaver's: the scene with its detail at the window's size, then without it from
         * half the window down to a sixth. A scene with [fine] detail may also hold the panel's
         * size where that is larger.
         */
        fun saver(width: Int, height: Int, panel: PanelSize, fine: Boolean): SceneLadder {
            val above = if (fine && panel.height > height && panel.width > width) detailed(panel.width, panel.height) else emptyList()
            val sizes = (2..6).map { d -> intArrayOf(part(width, d), part(height, d), width, height) }
            return SceneLadder("saver", above + detailed(width, height) + rungs(sizes), above.size, budgetMs = 24f, remembersUnusable = true)
        }

        /**
         * The live background's: the scene with its detail at the window's size, then at a half or
         * a third of it, drawn with its finish in one pass into a buffer of that size the
         * compositor scales, so the home keeps the GPU.
         */
        fun live(width: Int, height: Int): SceneLadder {
            val sizes = (2..3).map { d -> intArrayOf(part(width, d), part(height, d), part(width, d), part(height, d)) }
            return SceneLadder("live", detailed(width, height) + rungs(sizes), 0, budgetMs = 24f, remembersUnusable = false, direct = true)
        }
    }
}

/**
 * Where a scene was left on this TV: the rung it holds, the tries at a better one that have
 * failed, the starts since the last try, and why it cannot be shown if it cannot.
 */
internal data class SceneRecord(val step: Int, val fails: Int = 0, val starts: Int = 0, val problem: String? = null) {
    fun encode(): String = "$step:$fails:$starts:${problem.orEmpty()}"

    companion object {
        const val HEAVY = "heavy"
        const val BROKEN = "broken"

        fun decode(text: String?): SceneRecord? {
            val parts = text?.split(':') ?: return null
            if (parts.size != 4) return null
            val step = parts[0].toIntOrNull() ?: return null
            val fails = parts[1].toIntOrNull() ?: return null
            val starts = parts[2].toIntOrNull() ?: return null
            return SceneRecord(step.coerceAtLeast(0), fails.coerceIn(0, MAX_FAILS), starts.coerceAtLeast(0), parts[3].takeIf { it == HEAVY || it == BROKEN })
        }
    }
}

/**
 * What became of a frame: not drawn, drawn through the buffered path and timed until the GPU had
 * drawn its scene, meant for that path but drawn directly because no buffer came out, or drawn directly.
 */
internal enum class Drawn { No, Timed, Untimed, Direct }

/**
 * Times a scene's frames and acts on them through [steps]. A rung with detail always goes through
 * the buffered path and is always measured. On a [direct] ladder the others go through it only
 * while measured, which it is at its start, after each step, every
 * [REMEASURE_MS] of drawing and when its posts fall behind, until a window leaves nothing to decide.
 * Times are on a clock that cannot step, and on a clock of drawing that leaves out pauses.
 */
internal class SceneMeter(private val steps: SceneSteps, private val directLadder: Boolean, nowMs: Long, warmMs: Long, private val log: (String) -> Unit) {
    /** Said after a frame's cost in the log. */
    var note = ""
    private val direct: Boolean get() = directLadder && !steps.rung.detail
    private var settleUntil = nowMs + maxOf(SETTLE_MS, warmMs)
    var measuring = true
        private set
    /** Set once a window's worth of frames in a row could not be timed. */
    var timedOut = false
        private set
    private var dueMs = 0L
    private var quietUntil = 0L
    private var lateMs = 0f
    private val frames = FloatArray(WINDOW)
    private var n = 0
    private var windows = 0
    private var reported = false
    private var hopeless = 0
    private var stalled = 0
    private var untimed = 0

    /** Whether the frame drawn at [nowMs] goes through the buffered path. */
    fun buffered(nowMs: Long): Boolean = !direct || measuring && nowMs >= settleUntil - LEAD_MS

    /** Drawing goes on after a pause; what was being counted starts afresh. */
    fun resumed(nowMs: Long) {
        settleUntil = nowMs + SETTLE_MS
        n = 0
        lateMs = 0f
    }

    /** Takes a frame that took [tookMs], drawn at [nowMs] and [clockMs] into the scene's drawing. */
    fun frame(drawn: Drawn, tookMs: Float, nowMs: Long, clockMs: Long): StepChange {
        val rung = steps.rung
        if (!measuring) {
            if (drawn == Drawn.No) return StepChange.None
            var behind = false
            // Only a direct post is free of the GPU's own time. Held back past half its interval, it
            // waits on a GPU that is behind or on the home's own frames.
            if (drawn == Drawn.Direct) {
                val over = tookMs - rung.frameMs / 2f
                lateMs = if (over > 0f) lateMs + over else 0f
                behind = tookMs >= HOPELESS_MS || lateMs >= LATE_INTERVALS * rung.frameMs && clockMs >= quietUntil
            }
            if (behind || clockMs >= dueMs) start(nowMs, early = clockMs < dueMs)
            return StepChange.None
        }
        if (drawn == Drawn.No || drawn == Drawn.Direct || nowMs <= settleUntil) return StepChange.None
        // Only a frame that was meant to be timed and could not be counts against the scene.
        untimed = if (drawn == Drawn.Timed) 0 else untimed + 1
        if (untimed >= WINDOW) timedOut = true
        if (drawn != Drawn.Timed) return StepChange.None
        frames[n++] = tookMs
        hopeless = if (tookMs > HOPELESS_MS) hopeless + 1 else 0
        stalled = if (tookMs > 2f * rung.frameMs) stalled + 1 else 0
        var windowEnded = false
        val change = when {
            hopeless >= 3 -> steps.hopeless(tookMs)
            stalled >= STALLED_FRAMES -> steps.stalled(tookMs)
            n >= WINDOW -> {
                n = 0
                windows++
                windowEnded = true
                val median = frames.sorted()[WINDOW / 2]
                if (!reported || windows % 60 == 0) {
                    log("at ${rung.sceneWidth}x${rung.sceneHeight}${if (rung.detail) " with detail at ${rung.outWidth}x${rung.outHeight}" else ""}, ${rung.fps} fps, $median ms a frame$note${if (steps.trying) ", trying it" else ""}")
                    reported = true
                }
                steps.window(median)
            }
            else -> StepChange.None
        }
        if (change != StepChange.None) {
            n = 0
            hopeless = 0
            stalled = 0
            reported = false
        }
        if (change == StepChange.Stepped) settleUntil = nowMs + SETTLE_MS
        // A step or a give-up leaves the steps settled too; a new rung is measured before the measure ends.
        if (direct && windowEnded && steps.settled && (change == StepChange.None || change == StepChange.Kept)) {
            measuring = false
            dueMs = clockMs + REMEASURE_MS
            quietUntil = clockMs + QUIET_MS
            log("measured, the next measure after ${REMEASURE_MS / 1000} s of drawing")
        }
        return change
    }

    private fun start(nowMs: Long, early: Boolean) {
        measuring = true
        settleUntil = maxOf(settleUntil, nowMs + LEAD_MS)
        lateMs = 0f
        untimed = 0
        n = 0
        hopeless = 0
        stalled = 0
        reported = false
        log("is measured again${if (early) ", its frames fall behind" else ""}")
    }
}

/** What a measurement changed. */
internal enum class StepChange { None, Kept, Stepped, Unusable }

/**
 * Chooses the rung a scene runs at from what its frames cost. Two slow windows in a row step it
 * down, and the step is remembered. So that one bad evening is not kept for good, a later start
 * tries the rung above again: two windows with room to spare keep it, one without goes back, and
 * each failure doubles the starts before the next try.
 */
internal class SceneSteps(private val ladder: SceneLadder, saved: SceneRecord?) {
    private val size = ladder.rungs.size
    /** What to remember; it changes with [StepChange.Kept], [StepChange.Stepped] and [StepChange.Unusable]. */
    var record: SceneRecord
        private set
    var step: Int
        private set
    /** Whether the scene is on a rung it has yet to hold. */
    var trying: Boolean = false
        private set
    private var slowWindows = 0
    private var cleanWindows = 0

    init {
        val held = saved?.step?.coerceIn(0, size)
        when {
            saved == null || held == null -> {
                record = SceneRecord(ladder.base)
                step = ladder.base
            }
            saved.problem == SceneRecord.BROKEN -> {
                record = saved
                step = size
            }
            held > 0 && saved.starts + 1 >= (1 shl saved.fails.coerceIn(0, MAX_FAILS)) -> {
                record = saved.copy(step = held, starts = 0)
                step = held - 1
                trying = true
            }
            else -> {
                // With no rung above there is nothing to wait for.
                record = saved.copy(step = held, starts = if (held > 0) (saved.starts + 1).coerceAtMost(1 shl MAX_FAILS) else 0)
                step = held
            }
        }
    }

    val unusable: Boolean get() = step >= size
    val rung: SceneRung get() = ladder.rungs[step.coerceAtMost(size - 1)]
    /** What a frame may cost at the rung the scene is on. */
    val budgetMs: Float get() = ladder.budget(rung)
    /** Whether the windows so far leave nothing waiting on the next: no try under way and no slow window. */
    val settled: Boolean get() = !trying && slowWindows == 0

    /** The median cost of a window of frames. */
    fun window(medianMs: Float): StepChange {
        val slow = medianMs > ladder.budget(rung)
        if (trying) {
            if (medianMs > TRY_MARGIN * ladder.budget(rung)) return back(medianMs)
            if (++cleanWindows < 2) return StepChange.None
            trying = false
            record = SceneRecord(step)
            return StepChange.Kept
        }
        slowWindows = if (slow) slowWindows + 1 else 0
        return if (slowWindows >= 2) down(medianMs) else StepChange.None
    }

    /** Several frames in a row at more than twice their interval, each costing about [costMs]. */
    fun stalled(costMs: Float): StepChange = if (trying) back(costMs) else down(costMs)

    /** Frames so slow that no rung will hold. */
    fun hopeless(costMs: Float): StepChange {
        if (trying) return back(costMs)
        step = size
        return gone()
    }

    /** The program cannot be drawn at all. */
    fun broken(): StepChange {
        trying = false
        step = size
        record = SceneRecord(size, problem = SceneRecord.BROKEN)
        return StepChange.Unusable
    }

    /** Gives up a try: far over budget, the next one waits much longer. */
    private fun back(costMs: Float): StepChange {
        trying = false
        cleanWindows = 0
        val far = costMs > 2f * ladder.budget(rung)
        record = record.copy(fails = (record.fails + if (far) 3 else 1).coerceAtMost(MAX_FAILS), starts = 0)
        step = record.step
        return if (unusable) StepChange.Unusable else StepChange.Stepped
    }

    private fun down(costMs: Float): StepChange {
        slowWindows = 0
        var next = step + 1
        // A slower rate cannot save a frame that costs more than the slower interval allows.
        if (next < size) {
            val same = ladder.rungs[next].sceneWidth == rung.sceneWidth && ladder.rungs[next].outWidth == rung.outWidth && ladder.rungs[next].detail == rung.detail
            if (same && costMs > ladder.budget(ladder.rungs[next])) next++
        }
        step = next
        return gone()
    }

    private fun gone(): StepChange {
        val fails = (record.fails + 1).coerceAtMost(MAX_FAILS)
        record = when {
            !unusable -> SceneRecord(step, fails)
            ladder.remembersUnusable -> SceneRecord(size, fails, problem = SceneRecord.HEAVY)
            else -> SceneRecord(size - 1, fails)
        }
        return if (unusable) StepChange.Unusable else StepChange.Stepped
    }
}

/** What is remembered about scenes between starts, and what went wrong with one since the app started. */
internal class SceneMemory(context: Context) {
    private val prefs = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    /** A rung is a place on one ladder, so what is remembered is kept per ladder. */
    fun key(ladder: SceneLadder, style: ShaderStyle): String {
        val top = ladder.rungs.first()
        return "${prefix(ladder.use, style)}${top.outWidth}x${top.outHeight}/${ladder.rungs.size}/${ladder.base}"
    }

    private fun prefix(use: String, style: ShaderStyle): String = "${renderer(use)}:$use:${style.id}:${style.source.hashCode()}:"

    fun read(key: String): SceneRecord? = runCatching { SceneRecord.decode(prefs.getString(key, null)) }.getOrNull()

    fun write(key: String, record: SceneRecord) {
        prefs.edit().putString(key, record.encode()).apply()
    }

    /**
     * Drops what an earlier renderer remembered, whose steps say nothing about this one. It runs
     * once a process unless [again].
     */
    fun prune(again: Boolean = false) {
        if (pruned && !again) return
        pruned = true
        val stale = prefs.all.keys.filter { k ->
            k.substringBefore(':').toIntOrNull().let { it != null && it != renderer(k.substringAfter(':').substringBefore(':')) }
        }
        if (stale.isNotEmpty()) prefs.edit().apply { stale.forEach { remove(it) } }.apply()
    }

    /**
     * The steps a scene starts with, from what is remembered under [key]. A scene that waits out
     * its time as too heavy has this start [counted], which is what brings its next try.
     */
    fun stepsFor(key: String, ladder: SceneLadder, counted: Boolean): SceneSteps {
        val steps = SceneSteps(ladder, read(key))
        if (counted && steps.unusable && steps.record.problem == SceneRecord.HEAVY) write(key, steps.record)
        return steps
    }

    /**
     * Counts a start for [style] where the screensaver passes it over as too heavy, and says
     * whether the wait is over, so that it is shown again for a try.
     */
    fun passedOver(style: ShaderStyle): Boolean {
        val prefix = prefix("saver", style)
        var due = false
        for ((key, kept) in runCatching { prefs.all }.getOrNull().orEmpty()) {
            val record = SceneRecord.decode(kept as? String)?.takeIf { key.startsWith(prefix) && it.problem == SceneRecord.HEAVY } ?: continue
            if (record.starts + 1 >= (1 shl record.fails.coerceIn(0, MAX_FAILS))) due = true else write(key, record.copy(starts = record.starts + 1))
        }
        if (due) seen.remove(style.id)
        return due
    }

    /** Why the screensaver cannot show [style], as [SceneRecord.HEAVY] or [SceneRecord.BROKEN], or null when it can. */
    fun problem(style: ShaderStyle): String? {
        seen[style.id]?.let { return it }
        val prefix = prefix("saver", style)
        return runCatching { prefs.all }.getOrNull().orEmpty().entries.firstNotNullOfOrNull { (k, v) ->
            if (k.startsWith(prefix)) SceneRecord.decode(v as? String)?.problem else null
        }
    }

    companion object {
        const val FILE = "screensavers"
        @Volatile private var pruned = false

        private fun renderer(use: String): Int = if (use == "live") LIVE_RENDERER else RENDERER

        /** Problems met since the app started, by style id: [SceneRecord.HEAVY] or [SceneRecord.BROKEN]. */
        val seen = mutableStateMapOf<String, String>()
    }
}

/** Stands in for a scene's buffer once that is gone. */
internal val NO_SCENE: Shader by lazy { LinearGradient(0f, 0f, 1f, 0f, android.graphics.Color.BLACK, android.graphics.Color.BLACK, Shader.TileMode.CLAMP) }

/** A program compiled and checked against everything that will be set on it. */
@RequiresApi(33)
internal class Program(source: String) {
    val shader = RuntimeShader(source)
    private val decls = ShaderSource.uniforms(source).associateBy { it.name }
    private val noise = ShaderSource.wantsNoise(source)
    private val moves = "time" in decls
    private var width = 0f
    private var height = 0f
    private var hour = -1f

    fun float(name: String, vararg values: Float) {
        val d = decls[name] ?: return
        require(!d.color && !d.isInt && d.size == values.size) { "uniform $name should be a float with ${values.size} components" }
        shader.setFloatUniform(name, values)
    }

    /** A colour, taken as a colour or as three or four plain floats. */
    fun color(name: String, color: Color) {
        val d = decls[name] ?: return
        when {
            d.color -> shader.setColorUniform(name, color.toArgb())
            !d.isInt && d.size == 4 -> shader.setFloatUniform(name, color.red, color.green, color.blue, color.alpha)
            !d.isInt && d.size == 3 -> shader.setFloatUniform(name, color.red, color.green, color.blue)
            else -> throw IllegalArgumentException("uniform $name should be layout(color) uniform half4")
        }
    }

    /** A value the style gives for one of the program's own uniforms. */
    fun value(v: ShaderValue) {
        if (v.name in ShaderSource.PROVIDED) return
        val d = decls[v.name] ?: return
        val c = v.color
        when {
            c != null -> color(v.name, Color(c))
            d.color -> throw IllegalArgumentException("uniform ${v.name} needs a colour like \"#FFA86B\"")
            d.size != v.floats.size -> throw IllegalArgumentException("uniform ${v.name} needs ${d.size} numbers, not ${v.floats.size}")
            d.isInt -> shader.setIntUniform(v.name, IntArray(v.floats.size) { v.floats[it].toInt() })
            else -> shader.setFloatUniform(v.name, v.floats)
        }
    }

    /** Sets every uniform Lounge provides; the colours and the noise need setting only here. */
    fun provide(width: Float, height: Float, time: Float, hour: Float, colors: LoungeColors) {
        float("resolution", width, height)
        float("time", time)
        float("hour", hour)
        this.width = width
        this.height = height
        this.hour = hour
        color("velvet", colors.velvet)
        color("horizon", colors.horizon)
        color("curtain", colors.curtain)
        color("houselight", colors.houselight)
        color("ember", colors.ember)
        color("signal", colors.signal)
        color("dust", colors.dust)
        if (noise) shader.setInputShader(ShaderSource.NOISE, NoiseTexture.shader)
    }

    /** Sets what may change between frames, after [provide] has set the rest. */
    fun frame(width: Float, height: Float, time: Float, hour: Float) {
        if (width != this.width || height != this.height) {
            float("resolution", width, height)
            this.width = width
            this.height = height
        }
        if (moves) shader.setFloatUniform("time", time)
        if (hour != this.hour) {
            float("hour", hour)
            this.hour = hour
        }
    }
}

/** Compiles the program and sets everything once, so a mistake shows now and not in the middle of a draw. */
@RequiresApi(33)
internal fun compileScene(style: ShaderStyle, colors: LoungeColors): Result<Program> = runCatching {
    ShaderSource.problem(style.source)?.let { throw IllegalArgumentException(it) }
    Program(style.source).apply {
        provide(640f, 360f, 0f, 12f, colors)
        style.values.forEach { value(it) }
    }
}

/** The last pass over a scene, drawn into the surface's buffer: the room's light and the dither. */
@RequiresApi(33)
internal interface SceneFinish {
    /** Takes the scene as its `scene` input. */
    val shader: RuntimeShader
    /** The same pass for the scene's program itself, run at the buffer's own pixels. */
    val detailShader: RuntimeShader

    /**
     * Sets the uniforms of [target], one of the two, for a buffer of [width] by [height], [scale]
     * buffer pixels to one of the window's. False while there is nothing to light the scene with yet.
     */
    fun prepare(target: RuntimeShader, width: Float, height: Float, scale: Float): Boolean
}

/**
 * Draws a scene behind the window on a thread of its own, into a surface buffer the compositor
 * scales to the screen. The scene goes into a buffer of its own that the finish samples, timed
 * until the GPU has drawn it, or on a [SceneLadder.direct] ladder into the finish itself except
 * while [SceneMeter] measures it. A [paused] scene draws one frame on a new surface and then
 * nothing, and a [preview] remembers nothing.
 */
@RequiresApi(33)
internal class SceneRenderer(
    context: Context,
    private val style: ShaderStyle,
    private val colors: LoungeColors,
    private val finish: SceneFinish,
    private val ladderFor: (width: Int, height: Int) -> SceneLadder,
    private val preview: Boolean,
    private val speed: Float,
    private val onUnusable: (String) -> Unit,
    private val onShown: () -> Unit = {},
) : SurfaceHolder.Callback {
    private val thread = HandlerThread("lounge-scene").apply { start() }
    private val own = Handler(thread.looper)
    private val scope = CoroutineScope(SupervisorJob() + own.asCoroutineDispatcher())
    private val main = Handler(Looper.getMainLooper())
    // Not held back behind a pending traversal, so a size asked for lands in that traversal.
    private val mainAsync = Handler.createAsync(Looper.getMainLooper())
    private val memory = SceneMemory(context)
    @Volatile var paused: Boolean = false
    /** Held while a frame is recorded and posted, so none is posted once the surface is gone. */
    private val drawing = java.util.concurrent.locks.ReentrantLock()
    @Volatile private var holder: SurfaceHolder? = null
    /** Whether the surface has yet to show a frame. */
    @Volatile private var blank = true
    private var loop: Job? = null
    private var viewWidth = 0
    private var viewHeight = 0
    /** The view's holder, which outlives each surface, for asking a buffer size at any time. */
    @Volatile private var sizer: SurfaceHolder? = null
    private var direct = false
    /** The surface's buffer size as last reported. */
    @Volatile private var surfaceWidth = 0
    @Volatile private var surfaceHeight = 0
    /** When a live frame first found the surface at another size than its rung's, or 0. */
    private var unsizedSince = 0L
    private var warnedUnsized = false
    private var use = ""
    private var steps: SceneSteps? = null
    private var memoryKey = ""
    /** The buffer size last asked of the surface. */
    private var sizedWidth = 0
    private var sizedHeight = 0
    private var program: Program? = null
    private val paint = Paint()
    private val scenePaint = Paint()
    // The scene is drawn small into a buffer the GPU can sample, and the finish reads it scaled.
    private var sceneTarget: GpuBuffer? = null
    private var shownImage: Image? = null
    private var lastImage: Image? = null
    private var sceneShader: Shader? = null
    private var tiles: DetailTiles? = null
    private val share = DetailShare()
    /** One pixel drawn after a frame now and then, whose fence tells when the GPU was done with that frame. */
    private var mark: GpuBuffer? = null
    /** When the marked frame was started, or 0 while none is out, and what the last one cost. */
    private var markedAt = 0L
    private var markedMs = 0f
    private var sinceMark = 0
    /** What the last search took, while the GPU was drawing. */
    private var searchMs = 0f
    private val sceneMatrix = Matrix()
    private var given = false
    private var shown = false
    private var hour = localHour()
    private var hourAt = 0L

    override fun surfaceCreated(h: SurfaceHolder) {
        blank = true
        holder = h
        sizer = h
    }

    override fun surfaceChanged(h: SurfaceHolder, format: Int, width: Int, height: Int) {
        sizer = h
        surfaceWidth = width
        surfaceHeight = height
        scope.launch {
            if (viewWidth == 0) {
                viewWidth = width
                viewHeight = height
                start(ladderFor(width, height))
            } else if (sizedWidth != 0 && (width != sizedWidth || height != sizedHeight)) {
                // A surface came at another size than the rung's, so the size is asked again.
                askSize(sizedWidth, sizedHeight)
            }
        }
    }

    override fun surfaceDestroyed(h: SurfaceHolder) {
        // The loop finds no holder afterwards, and the frame it last posted is waited for.
        drawing.lock()
        try {
            holder = null
        } finally {
            drawing.unlock()
        }
        RenderFence.await()
        // Nothing is drawn until a surface returns, so the scene's buffers are not kept meanwhile.
        scope.launch { releaseSceneTarget() }
    }

    fun close() {
        scope.cancel()
        own.post {
            drawing.lock()
            try {
                releaseSceneTarget()
            } finally {
                drawing.unlock()
            }
        }
        thread.quitSafely()
    }

    /** The time of this thread's first vsync at least [delayMs] from now, in nanoseconds. */
    private suspend fun vsync(choreographer: Choreographer, delayMs: Long = 0L): Long = suspendCancellableCoroutine { c ->
        val callback = Choreographer.FrameCallback { at -> c.resume(at) }
        choreographer.postFrameCallbackDelayed(callback, delayMs)
        c.invokeOnCancellation { choreographer.removeFrameCallback(callback) }
    }

    private fun giveUp(why: String) {
        if (given) return
        given = true
        Log.w(TAG, "scene: $use ${style.id} given up: $why")
        loop?.cancel()
        loop = null
        main.post { onUnusable(why) }
    }

    private fun keep(s: SceneSteps) {
        if (!preview) memory.write(memoryKey, s.record)
    }

    /** Sizes the surface's buffer for the rung, so the compositor scales it to the screen. */
    private fun sizeSurface(rung: SceneRung) {
        if (sizedWidth == rung.outWidth && sizedHeight == rung.outHeight) return
        sizedWidth = rung.outWidth
        sizedHeight = rung.outHeight
        askSize(rung.outWidth, rung.outHeight)
    }

    /** Asks on the view's own thread, since setFixedSize asks for a layout. */
    private fun askSize(width: Int, height: Int) {
        val h = sizer
        mainAsync.post { h?.setFixedSize(width, height) }
    }

    private fun start(ladder: SceneLadder) {
        use = ladder.use
        direct = ladder.direct
        memoryKey = memory.key(ladder, style)
        if (!preview) memory.prune()
        val s = memory.stepsFor(memoryKey, ladder, counted = !preview)
        steps = s
        if (s.unusable) {
            giveUp(if (s.record.problem == SceneRecord.BROKEN) "it could not be drawn before" else "it was too heavy for this TV before")
            return
        }
        val compiled = compileScene(style, colors)
        program = compiled.getOrNull()
        if (program == null) {
            s.broken()
            keep(s)
            giveUp(compiled.exceptionOrNull()?.message ?: "the program does not compile")
            return
        }
        keep(s)
        sizedWidth = viewWidth
        sizedHeight = viewHeight
        sizeSurface(s.rung)
        Log.i(TAG, "scene: $use ${style.id} starts at ${s.rung.sceneWidth}x${s.rung.sceneHeight}${if (s.rung.detail) " with detail" else ""}, ${s.rung.fps} fps${if (s.trying) ", trying it" else ""}")
        loop = scope.launch { run(s) }
    }

    private suspend fun run(s: SceneSteps) {
        val choreographer = Choreographer.getInstance()
        var started = vsync(choreographer)
        var last = 0L
        val warm = android.os.Process.getStartUptimeMillis() + WARM_MS - SystemClock.uptimeMillis()
        val meter = SceneMeter(s, direct, SystemClock.uptimeMillis(), warm) { Log.i(TAG, "scene: $use ${style.id} $it") }
        var pausedAt = 0L
        while (true) {
            // Without a surface there is nothing to draw on, as when another app is in front.
            if (holder == null || paused && !blank) {
                if (pausedAt == 0L) {
                    pausedAt = System.nanoTime()
                    // A pause can last hours, so the scene's buffers go; the resume's settle leaves time to make them again.
                    releaseSceneTarget()
                }
                delay(200)
                continue
            }
            if (pausedAt != 0L) {
                // The scene carries on from where it stopped, and the measurements start afresh.
                started += System.nanoTime() - pausedAt
                pausedAt = 0L
                meter.resumed(SystemClock.uptimeMillis())
                unsizedSince = 0L
            }
            val rung = s.rung
            val buffered = meter.buffered(SystemClock.uptimeMillis())
            // A frame starts on the first vsync an interval after the last, with half a vsync of
            // slack; none is asked for sooner, so the thread sleeps through the ones between.
            val frameNs = rung.frameMs * 1_000_000L - 8_000_000L
            var at = vsync(choreographer, ((last + frameNs - System.nanoTime()) / 1_000_000L).coerceAtLeast(0L))
            while (at - last < frameNs) at = vsync(choreographer)
            last = at
            val t0 = System.nanoTime()
            val drawn = draw(rung, (at - started) / 1_000_000_000f * speed, buffered)
            val spent = (System.nanoTime() - t0) / 1_000_000f
            // What the GPU spent on a frame with detail is only known from the marks.
            val took = if (rung.detail && drawn == Drawn.Timed && spent < rung.frameMs) maxOf(spent - searchMs, markedMs) else spent
            if (rung.detail && drawn == Drawn.Timed) {
                share.frame(took, s.budgetMs)
                meter.note = " with ${(share.share * 100).toInt()} % drawn twice at most"
            }
            val change = meter.frame(drawn, took, SystemClock.uptimeMillis(), (at - started) / 1_000_000L)
            // The scene's buffers are kept through a measure, so a step in it does not make them again.
            if (drawn == Drawn.Direct && !meter.measuring && sceneTarget != null) releaseSceneTarget()
            if (meter.timedOut) {
                giveUp(UNTIMED)
                return
            }
            if (change == StepChange.None) continue
            keep(s)
            if (change == StepChange.Unusable) {
                giveUp("it is too heavy for this TV")
                return
            }
            if (change == StepChange.Stepped) sizeSurface(s.rung)
        }
    }

    /** Draws one frame, or none without a surface or anything to light it with. */
    private fun draw(rung: SceneRung, time: Float, buffered: Boolean): Drawn {
        drawing.lock()
        try {
            return drawLocked(rung, time, buffered)
        } finally {
            drawing.unlock()
        }
    }

    /**
     * Whether a live frame should be skipped while the surface has yet to take the rung's size,
     * since a frame at another size needs the buffered path. It waits [UNSIZED_MS] at most.
     */
    private fun awaitingSize(rung: SceneRung): Boolean {
        if (surfaceWidth == rung.outWidth && surfaceHeight == rung.outHeight) {
            unsizedSince = 0L
            return false
        }
        val now = SystemClock.uptimeMillis()
        if (unsizedSince == 0L) unsizedSince = now
        if (now - unsizedSince < UNSIZED_MS) return true
        if (!warnedUnsized) {
            warnedUnsized = true
            Log.w(TAG, "scene: $use ${style.id} draws at ${surfaceWidth}x$surfaceHeight, its surface has not taken ${rung.outWidth}x${rung.outHeight}")
        }
        return false
    }

    /** The buffer the scene is drawn into at [sw] by [sh]. */
    private fun sceneTarget(sw: Int, sh: Int): GpuBuffer {
        sceneTarget?.let { if (it.width == sw && it.height == sh) return it }
        releaseSceneTarget()
        // One frame is drawn per acquire, and two stay held, so the third image is always free.
        return GpuBuffer(sw, sh, images = 3, usage = if (steps?.rung?.detail == true) HardwareBuffer.USAGE_CPU_READ_OFTEN else 0L).also { sceneTarget = it }
    }

    /**
     * Draws the scene at the rung's size into a buffer the GPU can sample, as a shader scaled by [up],
     * or null when no buffer came out. Taking the buffer waits until the GPU has drawn it.
     */
    private fun renderScene(p: Program, rung: SceneRung, time: Float, up: Float): Shader? {
        val sw = rung.sceneWidth
        val sh = rung.sceneHeight
        // With detail the program is told the full size in both passes, so the two agree.
        if (rung.detail) p.frame(rung.outWidth.toFloat(), rung.outHeight.toFloat(), time, hourNow()) else p.frame(sw.toFloat(), sh.toFloat(), time, hourNow())
        val across = if (rung.detail) rung.outWidth else sw
        val down = if (rung.detail) rung.outHeight else sh
        if (!direct) return sceneBuffer(p, sw, sh, across, down, up)
        // A live scene makes its buffers at every measure, so a failure there gives way for now, not for good.
        return try {
            sceneBuffer(p, sw, sh, across, down, up)
        } catch (e: Exception) {
            Log.w(TAG, "scene: $use ${style.id} cannot use its buffer: $e")
            releaseSceneTarget()
            giveUp(UNTIMED)
            null
        }
    }

    /** Draws all [across] by [down] of [p], its uniforms set, into the scene's buffer; see [renderScene]. */
    private fun sceneBuffer(p: Program, sw: Int, sh: Int, across: Int, down: Int, up: Float): Shader? {
        scenePaint.shader = p.shader
        val target = sceneTarget(sw, sh)
        target.submit(wait = true) { c ->
            c.scale(sw.toFloat() / across, sh.toFloat() / down)
            c.drawRect(0f, 0f, across.toFloat(), down.toFloat(), scenePaint)
        }
        val image = target.take() ?: return null
        val buffer = image.hardwareBuffer
        val bitmap = buffer?.let { Bitmap.wrapHardwareBuffer(it, null) }
        buffer?.close()
        if (bitmap == null) {
            image.close()
            return null
        }
        // The frame before stays open until this one is posted, so the GPU never reads a refilled
        // buffer. Each frame wraps afresh: a kept Bitmap is not promised to show new content.
        lastImage?.close()
        lastImage = shownImage
        shownImage = image
        sceneMatrix.setScale(up, up)
        return BitmapShader(bitmap, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply {
            filterMode = BitmapShader.FILTER_MODE_LINEAR
            setLocalMatrix(sceneMatrix)
            sceneShader = this
        }
    }

    /** Draws the scene at full size over [canvas] in the tiles the last search found. */
    private fun drawDetail(canvas: Canvas, p: Program, rung: SceneRung) {
        // A first frame has no search before it, and searches its own, so that even one frame has its detail.
        val t = tiles ?: DetailTiles(rung.sceneWidth, rung.sceneHeight).also {
            tiles = it
            findDetail(it, rung)
        }
        if (t.used == 0) return
        finish.detailShader.setInputShader("scene", p.shader)
        paint.shader = finish.detailShader
        canvas.drawVertices(Canvas.VertexMode.TRIANGLES, t.used, t.corners, 0, t.corners, 0, t.cover, 0, null, 0, 0, paint)
    }

    /**
     * Searches the small picture just drawn. The next frame uses the answer: scenes move little in
     * a frame, and the search runs while the GPU draws this one.
     */
    private fun findDetail(t: DetailTiles, rung: SceneRung) {
        val t0 = System.nanoTime()
        val plane = shownImage?.planes?.get(0) ?: return
        t.find(plane.buffer.order(ByteOrder.nativeOrder()).asIntBuffer(), plane.rowStride / 4, rung.outWidth.toFloat() / rung.sceneWidth, rung.outHeight.toFloat() / rung.sceneHeight, share.share)
        searchMs = (System.nanoTime() - t0) / 1_000_000f
    }

    /** Marks the end of a frame started at [startedAt], every few frames, and reads the mark before it. */
    private fun markFrame(startedAt: Long) {
        if (++sinceMark < MARK_EVERY) return
        sinceMark = 0
        val m = mark ?: GpuBuffer(1, 1, images = 2).also { mark = it }
        if (markedAt != 0L) {
            m.take()?.use { i ->
                val doneAt = i.fence.use { f ->
                    f.awaitForever()
                    f.signalTime
                }
                if (doneAt != SyncFence.SIGNAL_TIME_INVALID && doneAt != SyncFence.SIGNAL_TIME_PENDING) markedMs = (doneAt - markedAt) / 1_000_000f
            }
        }
        m.submit(wait = false) { it.drawColor(android.graphics.Color.BLACK) }
        markedAt = startedAt
    }

    /** The scene as a shader the finish evaluates at [w] by [h] itself, in its own pass. */
    private fun directScene(p: Program, w: Int, h: Int, time: Float): Shader {
        p.frame(w.toFloat(), h.toFloat(), time, hourNow())
        return p.shader
    }

    private fun hourNow(): Float {
        val now = SystemClock.uptimeMillis()
        if (now - hourAt > 60_000L) {
            hour = localHour()
            hourAt = now
        }
        return hour
    }

    private fun releaseSceneTarget() {
        // The finish and its paint would otherwise hold the last buffer until the next frame.
        finish.shader.setInputShader("scene", NO_SCENE)
        finish.detailShader.setInputShader("scene", NO_SCENE)
        paint.shader = null
        lastImage?.close()
        lastImage = null
        shownImage?.close()
        shownImage = null
        sceneShader = null
        tiles = null
        mark?.close()
        mark = null
        markedAt = 0L
        markedMs = 0f
        sceneTarget?.close()
        sceneTarget = null
    }

    private fun drawLocked(rung: SceneRung, time: Float, buffered: Boolean): Drawn {
        val h = holder ?: return Drawn.No
        val p = program ?: return Drawn.No
        // Checked before locking, since a locked canvas is always posted.
        if (direct && awaitingSize(rung)) return Drawn.No
        val canvas: Canvas = try {
            h.lockHardwareCanvas()
        } catch (e: Exception) {
            Log.w(TAG, "scene: no canvas: $e")
            null
        } ?: return Drawn.No
        val startedAt = System.nanoTime()
        var drawn = Drawn.No
        var detailed = false
        try {
            val w = canvas.width
            val hgt = canvas.height
            // The canvas is the rung's own size once the surface has taken it, the window's before.
            // Off the rung's size the detail would be drawn for other pixels than the buffer's.
            val detail = rung.detail && w == rung.outWidth && hgt == rung.outHeight
            val scale = w.toFloat() / viewWidth
            if (finish.prepare(finish.shader, w.toFloat(), hgt.toFloat(), scale)) {
                val up = w.toFloat() / rung.sceneWidth
                var kind = Drawn.Timed
                val scene = when {
                    !direct -> renderScene(p, rung, time, up) ?: sceneShader
                    // Off the rung's size the scene is still drawn at the rung's size, then scaled.
                    rung.detail || buffered || w != rung.outWidth || hgt != rung.outHeight ->
                        renderScene(p, rung, time, up) ?: directScene(p, w, hgt, time).also { kind = Drawn.Untimed }
                    else -> directScene(p, w, hgt, time).also { kind = Drawn.Direct }
                }
                if (scene != null) {
                    // Set after the scene's uniforms: the finish keeps the scene as it is now.
                    finish.shader.setInputShader("scene", scene)
                    paint.shader = finish.shader
                    canvas.drawRect(0f, 0f, w.toFloat(), hgt.toFloat(), paint)
                    drawn = kind
                    if (detail && kind == Drawn.Timed && finish.prepare(finish.detailShader, w.toFloat(), hgt.toFloat(), scale)) {
                        drawDetail(canvas, p, rung)
                        detailed = true
                    }
                }
            }
            if (drawn == Drawn.No) canvas.drawColor(android.graphics.Color.BLACK)
        } catch (e: Exception) {
            Log.w(TAG, "scene: draw failed: $e")
            giveUp("it does not draw: $e")
        } finally {
            h.unlockCanvasAndPost(canvas)
        }
        if (detailed) {
            markFrame(startedAt)
            tiles?.let { findDetail(it, rung) }
        }
        if (drawn != Drawn.No) blank = false
        if (drawn != Drawn.No && !shown) {
            shown = true
            main.post(onShown)
        }
        return drawn
    }
}

/** The view [renderer] draws on. */
@RequiresApi(33)
internal fun sceneView(context: Context, renderer: SceneRenderer): SurfaceView = SurfaceView(context).apply {
    holder.addCallback(renderer)
    // The surface is made in the layout pass after the view's first, which a home at rest never asks for.
    post { requestLayout() }
}

/** The local time of day in hours, from 0 to 24. */
internal fun localHour(): Float {
    val c = Calendar.getInstance()
    return c.get(Calendar.HOUR_OF_DAY) + c.get(Calendar.MINUTE) / 60f
}
