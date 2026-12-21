package tv.lounge.feature.home.screensaver

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.HardwareRenderer
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.RenderNode
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.hardware.HardwareBuffer
import android.media.Image
import android.media.ImageReader
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.util.Log
import android.view.Choreographer
import android.view.SurfaceHolder
import androidx.annotation.RequiresApi
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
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
private const val WINDOW = 45
private const val SETTLE_MS = 2_500L
/**
 * Nothing is measured until the app has run this long: its own start keeps the GPU busy, and a
 * step down taken then would be remembered.
 */
private const val WARM_MS = 15_000L
/** Frames this slow, three in a row, mean no step down will save the scene, so it ends at once. */
private const val HOPELESS_MS = 500f
/** Frames in a row at more than twice their interval before a step is taken without waiting for a window. */
private const val STALLED_FRAMES = 6
/** A try at a better rung waits for twice as many starts after each one that fails, up to this many doublings. */
private const val MAX_FAILS = 6
/** A try at a better rung is kept only if it holds within this share of the budget, so it is not kept on the edge. */
private const val TRY_MARGIN = 0.85f
/** How long a direct frame waits for the surface to take its rung's size before it is drawn at the surface's. */
private const val UNSIZED_MS = 1_000L
/** Why a scene whose frames cannot be timed gives way. It reads as too heavy, so the home tries it again later. */
private const val UNTIMED = "its frames cannot be timed, so it is taken as too heavy for now"
/** Bumped when the renderer changes what a frame costs, so remembered steps start over. */
private const val RENDERER = 7
/** The same for the live background, whose frames are drawn differently. */
private const val LIVE_RENDERER = 8

/** One size and rate a scene can be drawn at: the scene's own pixels, the buffer the finish fills, and the interval between frames. */
internal data class SceneRung(val sceneWidth: Int, val sceneHeight: Int, val outWidth: Int, val outHeight: Int, val frameMs: Long) {
    val fps: Int get() = (1000L / frameMs).toInt()
}

/**
 * The steps a scene takes as it proves too heavy, best first: the frame rate drops before the
 * picture shrinks. A scene new to this TV starts at [base]; the rungs before it are only reached
 * by holding them. [budgetMs] is what a frame may cost at 30 frames a second. A [direct] scene is
 * drawn within the finish's own pass, which needs every rung's scene to be its output's size.
 */
internal class SceneLadder(val use: String, val rungs: List<SceneRung>, val base: Int, val budgetMs: Float, val remembersUnusable: Boolean, val direct: Boolean = false) {
    fun budget(rung: SceneRung): Float = budgetMs * rung.frameMs / 33f

    companion object {
        private val RATES = listOf(33L, 50L)

        private fun rungs(sizes: List<IntArray>): List<SceneRung> = sizes.flatMap { s -> RATES.map { SceneRung(s[0], s[1], s[2], s[3], it) } }

        private fun part(of: Int, divisor: Int): Int = ceil(of / divisor.toFloat()).toInt().coerceAtLeast(1)

        /**
         * The screensaver's: the scene from half the window down to a sixth, finished at the
         * window's size. A scene with fine detail may also hold the window's own size, and the
         * panel's where that is larger.
         */
        fun saver(width: Int, height: Int, panel: PanelSize, fine: Boolean): SceneLadder {
            val sizes = ArrayList<IntArray>()
            if (fine && panel.height > height && panel.width > width) sizes += intArrayOf(panel.width, panel.height, panel.width, panel.height)
            if (fine) sizes += intArrayOf(width, height, width, height)
            val base = sizes.size * RATES.size
            for (d in 2..6) sizes += intArrayOf(part(width, d), part(height, d), width, height)
            return SceneLadder("saver", rungs(sizes), base, budgetMs = 24f, remembersUnusable = true)
        }

        /**
         * The live background's: the scene at a half or a third of the window, drawn with its
         * finish in one pass into a buffer of that size the compositor scales, so the home keeps
         * the GPU.
         */
        fun live(width: Int, height: Int): SceneLadder {
            val sizes = (2..3).map { d -> intArrayOf(part(width, d), part(height, d), part(width, d), part(height, d)) }
            return SceneLadder("live", rungs(sizes), 0, budgetMs = 24f, remembersUnusable = false, direct = true)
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

/** What became of a frame: not drawn, drawn and timed until the GPU had drawn it, or drawn untimed. */
private enum class Drawn { No, Timed, Untimed }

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
            val same = ladder.rungs[next].sceneWidth == rung.sceneWidth && ladder.rungs[next].outWidth == rung.outWidth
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

    /**
     * Sets the pass's uniforms for a buffer of [width] by [height], [scale] buffer pixels to one
     * of the window's. False while there is nothing to light the scene with yet.
     */
    fun prepare(width: Float, height: Float, scale: Float): Boolean
}

/**
 * Draws a scene behind the window on a thread of its own, into a surface buffer the compositor
 * scales to the screen; the scene goes into a buffer of its own that the finish samples, or on a
 * [SceneLadder.direct] ladder into the finish itself. Each frame is timed until the GPU has drawn
 * its scene, and [SceneSteps] chooses the rung from that. Nothing is drawn while [paused], and a
 * [preview] remembers nothing.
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
    /** Held while a frame is drawn, so the surface is never used after it is destroyed. */
    private val drawing = java.util.concurrent.locks.ReentrantLock()
    @Volatile private var holder: SurfaceHolder? = null
    private var loop: Job? = null
    private var viewWidth = 0
    private var viewHeight = 0
    /** The view's holder, which outlives each surface, for asking a buffer size at any time. */
    @Volatile private var sizer: SurfaceHolder? = null
    private var direct = false
    // A one-pixel frame drawn after each direct one. Its fence is relied on to follow the direct
    // frame's GPU work: Vulkan promises that, and GL drivers run a context's work in order.
    private val waitNode = RenderNode("lounge-scene-wait")
    private var waitRenderer: HardwareRenderer? = null
    private var waitReader: ImageReader? = null
    /** Direct frames in a row that could not be counted: not waited for, or drawn at another size than the rung's. */
    private var untimed = 0
    private var warnedUntimed = false
    /** The surface's buffer size as last reported. */
    @Volatile private var surfaceWidth = 0
    @Volatile private var surfaceHeight = 0
    /** When a direct frame first found the surface at another size than its rung's, or 0. */
    private var unsizedSince = 0L
    /** Whether the last direct frame was drawn at its rung's size. */
    private var drewAtRung = false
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
    private val sceneNode = RenderNode("lounge-scene")
    private var sceneRenderer: HardwareRenderer? = null
    private var sceneReader: ImageReader? = null
    private var sceneWidth = 0
    private var sceneHeight = 0
    private var shownImage: Image? = null
    private var lastImage: Image? = null
    private var sceneShader: Shader? = null
    private val noScene = LinearGradient(0f, 0f, 1f, 0f, android.graphics.Color.BLACK, android.graphics.Color.BLACK, Shader.TileMode.CLAMP)
    private val sceneMatrix = Matrix()
    private var given = false
    private var shown = false
    private var hour = localHour()
    private var hourAt = 0L

    override fun surfaceCreated(h: SurfaceHolder) {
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
        // Waits for at most the frame in flight; the loop finds no holder afterwards.
        drawing.lock()
        try {
            holder = null
        } finally {
            drawing.unlock()
        }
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
        val s = SceneSteps(ladder, memory.read(memoryKey))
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
        Log.i(TAG, "scene: $use ${style.id} starts at ${s.rung.sceneWidth}x${s.rung.sceneHeight}, ${s.rung.fps} fps${if (s.trying) ", trying it" else ""}")
        loop = scope.launch { run(s) }
    }

    private suspend fun run(s: SceneSteps) {
        val choreographer = Choreographer.getInstance()
        var started = vsync(choreographer)
        var last = 0L
        val warm = android.os.Process.getStartUptimeMillis() + WARM_MS - android.os.SystemClock.uptimeMillis()
        var settleUntil = System.currentTimeMillis() + maxOf(SETTLE_MS, warm)
        val frames = FloatArray(WINDOW)
        var n = 0
        var windows = 0
        var pausedAt = 0L
        var reported = false
        var hopeless = 0
        var stalled = 0

        /** Acts on what a measurement changed; false when the scene has ended. */
        fun after(change: StepChange): Boolean {
            if (change == StepChange.None) return true
            keep(s)
            if (change == StepChange.Unusable) {
                giveUp("it is too heavy for this TV")
                return false
            }
            if (change == StepChange.Stepped) {
                sizeSurface(s.rung)
                settleUntil = System.currentTimeMillis() + SETTLE_MS
            }
            n = 0
            hopeless = 0
            stalled = 0
            reported = false
            return true
        }

        while (true) {
            // Without a surface there is nothing to draw on, as when another app is in front.
            if (paused || holder == null) {
                if (pausedAt == 0L) pausedAt = System.nanoTime()
                delay(200)
                continue
            }
            if (pausedAt != 0L) {
                // The scene carries on from where it stopped, and the measurements start afresh.
                started += System.nanoTime() - pausedAt
                pausedAt = 0L
                settleUntil = System.currentTimeMillis() + SETTLE_MS
                n = 0
                unsizedSince = 0L
            }
            val rung = s.rung
            // A frame starts on the first vsync an interval after the last, with half a vsync of
            // slack; none is asked for sooner, so the thread sleeps through the ones between.
            val frameNs = rung.frameMs * 1_000_000L - 8_000_000L
            var at = vsync(choreographer, ((last + frameNs - System.nanoTime()) / 1_000_000L).coerceAtLeast(0L))
            while (at - last < frameNs) at = vsync(choreographer)
            last = at
            val t0 = System.nanoTime()
            val drawn = draw(rung, (at - started) / 1_000_000_000f * speed)
            val took = (System.nanoTime() - t0) / 1_000_000f
            // A frame that was not drawn, or not waited for, says nothing of what it cost.
            if (drawn == Drawn.Timed && System.currentTimeMillis() > settleUntil) {
                frames[n++] = took
                hopeless = if (took > HOPELESS_MS) hopeless + 1 else 0
                stalled = if (took > 2f * rung.frameMs) stalled + 1 else 0
                val change = when {
                    hopeless >= 3 -> s.hopeless(took)
                    stalled >= STALLED_FRAMES -> s.stalled(took)
                    n >= WINDOW -> {
                        n = 0
                        windows++
                        val median = frames.sorted()[WINDOW / 2]
                        if (!reported || windows % 60 == 0) {
                            Log.i(TAG, "scene: $use ${style.id} at ${rung.sceneWidth}x${rung.sceneHeight}, ${rung.fps} fps, $median ms a frame${if (s.trying) ", trying it" else ""}")
                            reported = true
                        }
                        s.window(median)
                    }
                    else -> StepChange.None
                }
                if (!after(change)) return
            }
        }
    }

    /** Draws one frame, or none without a surface or anything to light it with. */
    private fun draw(rung: SceneRung, time: Float): Drawn {
        drawing.lock()
        val posted = try {
            drawLocked(rung, time)
        } finally {
            drawing.unlock()
        }
        if (!posted) return Drawn.No
        if (!direct) return Drawn.Timed
        // Outside the lock, so a surface going never waits on the GPU; the wait uses nothing of it.
        if (awaitGpu() && drewAtRung) {
            untimed = 0
            return Drawn.Timed
        }
        // Frames that cannot be counted could hide a scene too heavy for this TV.
        if (++untimed >= WINDOW) giveUp(UNTIMED)
        return Drawn.Untimed
    }

    /**
     * Whether a direct frame should be skipped while the surface has yet to take the rung's size,
     * so the scene is not drawn at more pixels than the rung asks for. It waits [UNSIZED_MS] at most.
     */
    private fun awaitingSize(rung: SceneRung): Boolean {
        if (surfaceWidth == rung.outWidth && surfaceHeight == rung.outHeight) {
            unsizedSince = 0L
            return false
        }
        val now = android.os.SystemClock.uptimeMillis()
        if (unsizedSince == 0L) unsizedSince = now
        if (now - unsizedSince < UNSIZED_MS) return true
        if (!warnedUnsized) {
            warnedUnsized = true
            Log.w(TAG, "scene: $use ${style.id} draws at ${surfaceWidth}x$surfaceHeight, its surface has not taken ${rung.outWidth}x${rung.outHeight}")
        }
        return false
    }

    /** Draws the scene at [sw] by [sh] into a buffer the GPU can sample, as a shader scaled by [up]. */
    private fun renderScene(p: Program, sw: Int, sh: Int, time: Float, up: Float): Shader? {
        if (sw != sceneWidth || sh != sceneHeight) {
            releaseSceneTarget()
            val reader = ImageReader.newInstance(sw, sh, PixelFormat.RGBA_8888, 3, HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE or HardwareBuffer.USAGE_GPU_COLOR_OUTPUT)
            sceneReader = reader
            sceneRenderer = HardwareRenderer().apply {
                isOpaque = true
                setLightSourceGeometry(0f, 0f, 800f, 20f)
                setLightSourceAlpha(0f, 0f)
                setSurface(reader.surface)
                setContentRoot(sceneNode)
            }
            sceneWidth = sw
            sceneHeight = sh
        }
        p.frame(sw.toFloat(), sh.toFloat(), time, hourNow())
        scenePaint.shader = p.shader
        sceneNode.setPosition(0, 0, sw, sh)
        val sc = sceneNode.beginRecording(sw, sh)
        try {
            sc.drawRect(0f, 0f, sw.toFloat(), sh.toFloat(), scenePaint)
        } finally {
            sceneNode.endRecording()
        }
        sceneRenderer?.createRenderRequest()?.setWaitForPresent(true)?.syncAndDraw()
        // One frame is drawn per acquire, and two stay held, so the third slot is always this one.
        val image = sceneReader?.acquireNextImage() ?: return sceneShader
        val buffer = image.hardwareBuffer
        val bitmap = buffer?.let { Bitmap.wrapHardwareBuffer(it, null) }
        buffer?.close()
        if (bitmap == null) {
            image.close()
            return sceneShader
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

    /** The scene as a shader the finish evaluates at [w] by [h] itself, in its own pass. */
    private fun directScene(p: Program, w: Int, h: Int, time: Float): Shader {
        p.frame(w.toFloat(), h.toFloat(), time, hourNow())
        return p.shader
    }

    /**
     * Waits until the GPU has finished the frames posted before, by drawing one pixel after them.
     * False when no such frame came out; the pair is then made afresh for the next frame.
     */
    private fun awaitGpu(): Boolean {
        try {
            val reader = waitReader ?: makeWait()
            // Recorded afresh each time, since a frame with nothing changed is skipped.
            waitNode.beginRecording(1, 1).drawColor(android.graphics.Color.BLACK)
            waitNode.endRecording()
            waitRenderer?.createRenderRequest()?.setWaitForPresent(true)?.syncAndDraw()
            // Acquiring waits on the buffer's fence; nothing reads the pixel, so it is let go at once.
            val image = reader.acquireLatestImage()
            if (image != null) {
                image.close()
                return true
            }
        } catch (e: Exception) {
            releaseWait()
            Log.w(TAG, "scene: cannot wait for the GPU: $e")
            giveUp(UNTIMED)
            return false
        }
        releaseWait()
        if (!warnedUntimed) {
            warnedUntimed = true
            Log.w(TAG, "scene: $use ${style.id} drew a frame that could not be timed")
        }
        return false
    }

    /** Makes the one-pixel reader and its renderer together, leaving neither behind if one fails. */
    private fun makeWait(): ImageReader {
        val reader = ImageReader.newInstance(1, 1, PixelFormat.RGBA_8888, 2, HardwareBuffer.USAGE_GPU_COLOR_OUTPUT)
        var renderer: HardwareRenderer? = null
        try {
            renderer = HardwareRenderer()
            waitNode.setPosition(0, 0, 1, 1)
            renderer.setContentRoot(waitNode)
            renderer.setSurface(reader.surface)
        } catch (e: Exception) {
            renderer?.destroy()
            reader.close()
            throw e
        }
        waitReader = reader
        waitRenderer = renderer
        return reader
    }

    private fun releaseWait() {
        waitRenderer?.destroy()
        waitRenderer = null
        waitReader?.close()
        waitReader = null
    }

    private fun hourNow(): Float {
        val now = System.currentTimeMillis()
        if (now - hourAt > 60_000L) {
            hour = localHour()
            hourAt = now
        }
        return hour
    }

    private fun releaseSceneTarget() {
        // The finish and its paint would otherwise hold the last buffer until the next frame.
        finish.shader.setInputShader("scene", noScene)
        paint.shader = null
        lastImage?.close()
        lastImage = null
        shownImage?.close()
        shownImage = null
        sceneShader = null
        sceneRenderer?.destroy()
        sceneRenderer = null
        sceneReader?.close()
        sceneReader = null
        sceneWidth = 0
        sceneHeight = 0
        releaseWait()
    }

    private fun drawLocked(rung: SceneRung, time: Float): Boolean {
        val h = holder ?: return false
        val p = program ?: return false
        // Checked before locking, since a locked canvas is always posted.
        if (direct && awaitingSize(rung)) return false
        val canvas: Canvas = try {
            h.lockHardwareCanvas()
        } catch (e: Exception) {
            Log.w(TAG, "scene: no canvas: $e")
            null
        } ?: return false
        var posted = false
        try {
            val w = canvas.width
            val hgt = canvas.height
            drewAtRung = w == rung.outWidth && hgt == rung.outHeight
            // The canvas is the rung's own size once the surface has taken it, the window's before.
            if (finish.prepare(w.toFloat(), hgt.toFloat(), w.toFloat() / viewWidth)) {
                val scene = if (direct) directScene(p, w, hgt, time) else renderScene(p, rung.sceneWidth, rung.sceneHeight, time, w.toFloat() / rung.sceneWidth)
                if (scene != null) {
                    // Set after the scene's uniforms: the finish keeps the scene as it is now.
                    finish.shader.setInputShader("scene", scene)
                    paint.shader = finish.shader
                    canvas.drawRect(0f, 0f, w.toFloat(), hgt.toFloat(), paint)
                    posted = true
                }
            }
            if (!posted) canvas.drawColor(android.graphics.Color.BLACK)
        } catch (e: Exception) {
            Log.w(TAG, "scene: draw failed: $e")
            giveUp("it does not draw: $e")
        } finally {
            h.unlockCanvasAndPost(canvas)
        }
        if (posted && !shown) {
            shown = true
            main.post(onShown)
        }
        return posted
    }
}

/** The local time of day in hours, from 0 to 24. */
internal fun localHour(): Float {
    val c = Calendar.getInstance()
    return c.get(Calendar.HOUR_OF_DAY) + c.get(Calendar.MINUTE) / 60f
}
