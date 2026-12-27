package tv.lounge.feature.home.screensaver.flat

import android.content.Context
import android.graphics.Canvas
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.Process
import android.os.SystemClock
import android.util.Log
import android.view.Choreographer
import android.view.SurfaceHolder
import android.view.SurfaceView
import tv.lounge.feature.home.screensaver.RenderFence
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

private const val TAG = "Lounge"
/** How far a scene's clock runs before it begins again, in seconds. */
private const val WRAPS_AFTER_S = 14_400.0
/** The tallest buffer a scene is drawn into; the compositor scales it to a larger window. */
private const val TALLEST = 1080
/** Frames whose cost is looked at together, those left out while the app warms up, and those left out after a pause. */
private const val LOOKED_AT = 60
private const val WARMING = 300
private const val LEFT_OUT = 30

/**
 * Chooses the interval between frames, in milliseconds. A scene slows down when most frames cost
 * nearly all of it, and is never given up, since a slow flat scene still looks right.
 */
internal class FlatPace {
    var frameMs = INTERVALS.first()
        private set
    private var skip = WARMING
    private var seen = 0
    private var slow = 0

    /** Drawing goes on after a pause, at full pace again. */
    fun resumed() {
        frameMs = INTERVALS.first()
        skip = maxOf(skip, LEFT_OUT)
        seen = 0
        slow = 0
    }

    /** Takes a frame's cost and says whether the pace changed. */
    fun frame(tookMs: Float): Boolean {
        if (skip > 0) {
            skip--
            return false
        }
        if (tookMs > 0.8f * frameMs) slow++
        if (++seen < LOOKED_AT) return false
        val behind = slow > LOOKED_AT / 2
        seen = 0
        slow = 0
        val next = INTERVALS.getOrNull(INTERVALS.indexOf(frameMs) + 1)
        if (!behind || next == null) return false
        frameMs = next
        skip = LEFT_OUT
        return true
    }

    companion object {
        val INTERVALS = listOf(33L, 50L, 66L)
    }
}

/**
 * Draws a flat scene on a surface of its own, on a thread of its own. [light] is drawn over each
 * frame, with the frame's width and height, and [onFailed] is told once when the scene cannot be drawn.
 */
internal class FlatRenderer(
    private val id: String,
    private val colors: FlatColors,
    private val speed: Float,
    private val light: (Canvas, Int, Int) -> Unit,
    private val onFailed: (String) -> Unit,
    private val onShown: () -> Unit = {},
) : SurfaceHolder.Callback {
    private val thread = HandlerThread("lounge-flat", Process.THREAD_PRIORITY_DISPLAY).apply { start() }
    private val own = Handler(thread.looper)
    private val main = Handler(Looper.getMainLooper())
    private val drawing = ReentrantLock()
    private var holder: SurfaceHolder? = null
    private val pace = FlatPace()
    private var scene: FlatScene? = null
    private var width = 0
    private var height = 0
    // Seconds into the scene. It starts by the clock, so a change of theme does not send it back,
    // and begins again every few hours: a scene takes a number too small to hold more.
    private var at = (SystemClock.uptimeMillis() % 3_600_000L) / 1000.0 * speed
    private var lastNs = 0L
    private var running = false
    private var failed = false
    private var shown = false
    private var count = 0
    private var spent = 0f
    /** Whether the surface has yet to be given a picture, which it gets even while paused. */
    private var blank = true

    @Volatile var paused = false
        set(value) {
            field = value
            if (!value) own.post(::wake)
        }

    override fun surfaceCreated(h: SurfaceHolder) = drawing.withLock {
        holder = h
        blank = true
    }

    override fun surfaceChanged(h: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (height > TALLEST) {
            h.setFixedSize(width * TALLEST / height, TALLEST)
            return
        }
        own.post(::wake)
    }

    override fun surfaceDestroyed(h: SurfaceHolder) {
        // The loop finds no holder afterwards, and the frame it last posted is waited for.
        drawing.withLock { holder = null }
        RenderFence.await()
    }

    fun close() {
        drawing.withLock { holder = null }
        thread.quitSafely()
    }

    private val tick = Choreographer.FrameCallback { now -> frame(now) }

    private fun wake() {
        if (running || failed) return
        running = true
        lastNs = 0L
        pace.resumed()
        Choreographer.getInstance().postFrameCallback(tick)
    }

    private fun frame(now: Long) {
        val more = drawing.withLock { holder != null && (!paused || blank) }
        if (!more || failed) {
            running = false
            return
        }
        // A vsync that comes a little early is not worth waiting another one for.
        if (lastNs != 0L && now - lastNs < pace.frameMs * 1_000_000L - 8_000_000L) {
            Choreographer.getInstance().postFrameCallback(tick)
            return
        }
        if (lastNs != 0L) at = (at + ((now - lastNs) / 1_000_000_000.0).coerceAtMost(0.1) * speed) % WRAPS_AFTER_S
        lastNs = now
        val t0 = System.nanoTime()
        if (draw()) {
            val took = (System.nanoTime() - t0) / 1_000_000f
            spent += took
            if (++count == 300) Log.i(TAG, "scene: flat $id at ${width}x$height, ${1000 / pace.frameMs} fps, ${spent / count} ms a frame")
            if (pace.frame(took)) Log.i(TAG, "scene: flat $id slows to ${1000 / pace.frameMs} fps")
        }
        val wait = pace.frameMs - 12L - (System.nanoTime() - now) / 1_000_000L
        Choreographer.getInstance().postFrameCallbackDelayed(tick, wait.coerceAtLeast(0L))
    }

    private fun draw(): Boolean = drawing.withLock {
        val h = holder ?: return false
        val canvas = runCatching { h.lockHardwareCanvas() }.getOrNull() ?: return false
        try {
            if (scene == null || width != canvas.width || height != canvas.height) {
                width = canvas.width
                height = canvas.height
                scene = FlatScenes.make(id, colors, width, height) ?: throw IllegalStateException("no such scene")
            }
            canvas.save()
            scene?.draw(canvas, at.toFloat())
            canvas.restore()
            light(canvas, width, height)
            blank = false
        } catch (e: Exception) {
            Log.w(TAG, "scene: flat $id cannot be drawn: $e")
            failed = true
            main.post { onFailed("it does not draw: $e") }
        } catch (e: OutOfMemoryError) {
            // A scene may keep a picture the size of the window, which a TV short of memory cannot give.
            Log.w(TAG, "scene: flat $id has no memory to draw in")
            scene = null
            failed = true
            main.post { onFailed("this TV has no memory for it") }
        } finally {
            h.unlockCanvasAndPost(canvas)
        }
        if (!shown && !failed) {
            shown = true
            main.post(onShown)
        }
        !failed
    }
}

/** The view [renderer] draws on. */
internal fun flatView(context: Context, renderer: FlatRenderer): SurfaceView = SurfaceView(context).apply {
    holder.addCallback(renderer)
    // The surface is made in the layout pass after the view's first, which a home at rest never asks for.
    post { requestLayout() }
}
