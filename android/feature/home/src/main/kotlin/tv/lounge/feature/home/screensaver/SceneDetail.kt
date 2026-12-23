package tv.lounge.feature.home.screensaver

import android.graphics.Canvas
import android.graphics.HardwareRenderer
import android.graphics.PixelFormat
import android.graphics.RenderNode
import android.hardware.HardwareBuffer
import android.media.Image
import android.media.ImageReader
import androidx.annotation.RequiresApi
import java.nio.IntBuffer
import kotlin.math.abs

/** Pixels of the small picture along a tile's side. */
private const val TILE = 3
/** How far off a tile must be, of 255, before its detail is worth drawing. */
internal const val WORTH_DRAWING = 8
/** White, for a corner fully covered. */
private const val OPAQUE = -1
/** The share of the screen whose detail is drawn: where it starts, and how far it may move. */
private const val SHARE_START = 0.06f
private const val SHARE_LEAST = 0.01f
private const val SHARE_MOST = 0.4f
/** Frames averaged before the share moves: while it is still being found, and after. */
private const val FINDING_FRAMES = 10
private const val SETTLED_FRAMES = 45
/** Parts of the budget: the share grows under the first and shrinks over the second. */
private const val ROOM = 0.76f
private const val FULL = 0.86f

/** A buffer the GPU draws into off the screen. */
@RequiresApi(33)
internal class GpuBuffer(val width: Int, val height: Int, images: Int, usage: Long = 0L) {
    private val node = RenderNode("lounge-buffer").also { it.setPosition(0, 0, width, height) }
    private val reader = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, images, HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE or HardwareBuffer.USAGE_GPU_COLOR_OUTPUT or usage)
    private val renderer = HardwareRenderer().apply {
        isOpaque = true
        setLightSourceGeometry(0f, 0f, 800f, 20f)
        setLightSourceAlpha(0f, 0f)
        setSurface(reader.surface)
        setContentRoot(node)
    }

    /** Hands the GPU a frame, and with [wait] returns only once it has been drawn. */
    fun submit(wait: Boolean, block: (Canvas) -> Unit) {
        val canvas = node.beginRecording(width, height)
        try {
            block(canvas)
        } finally {
            node.endRecording()
        }
        renderer.createRenderRequest().setWaitForPresent(wait).syncAndDraw()
    }

    /** The oldest frame not yet taken, or null when there is none. The caller closes it. */
    fun take(): Image? = reader.acquireNextImage()

    fun close() {
        renderer.destroy()
        reader.close()
    }
}

/**
 * Moves the share of the screen that gets its detail, so a frame's cost stays inside its budget.
 * It moves in large steps until it first meets the budget, then in small ones that cannot be seen.
 */
internal class DetailShare {
    var share = SHARE_START
        private set
    private var settled = false
    private var total = 0f
    private var n = 0

    /** Takes a frame that cost [tookMs] of [budgetMs]. */
    fun frame(tookMs: Float, budgetMs: Float) {
        // One long hitch counts as one slow frame, not as many.
        total += tookMs.coerceAtMost(2f * budgetMs)
        if (++n < (if (settled) SETTLED_FRAMES else FINDING_FRAMES)) return
        val mean = total / n
        total = 0f
        n = 0
        val by = when {
            mean > budgetMs -> 0.75f
            mean > FULL * budgetMs -> 0.93f
            mean >= ROOM * budgetMs -> 1f
            settled -> 1.07f
            else -> 1.3f
        }
        if (by <= 1f) settled = true
        share = (share * by).coerceIn(SHARE_LEAST, SHARE_MOST)
    }
}

/**
 * The lowest score to draw at, so that no more than [most] tiles are drawn, the worst first.
 * [counts] holds how many tiles have each score from 0 to 255.
 */
internal fun scoreToDraw(counts: IntArray, most: Int): Int {
    var sum = 0
    for (score in 255 downTo WORTH_DRAWING) {
        sum += counts[score]
        if (sum > most) return score + 1
    }
    return WORTH_DRAWING
}

/**
 * Finds the tiles of the screen where a small picture of [width] by [height] scaled up would look
 * soft or stepped, for the scene to be drawn there again at full size. A tile's score is how far
 * the brightness bends inside it, which is what scaling up gets wrong.
 */
internal class DetailTiles(private val width: Int, private val height: Int) {
    private val across = (width + TILE - 1) / TILE
    private val down = (height + TILE - 1) / TILE
    private val scores = IntArray(across * down)
    private val counts = IntArray(256)
    // Three rows of brightness: the one being scored and those above and below it.
    private var above = IntArray(width)
    private var here = IntArray(width)
    private var below = IntArray(width)
    private val row = IntArray(width)
    /** Two triangles for each run of tiles, as x and y. */
    var corners = FloatArray(4096)
        private set
    /** How strongly the detail covers the small picture at each corner, as white of that opacity. */
    var cover = IntArray(2048)
        private set
    /** How many numbers of [corners] are in use. */
    var used = 0
        private set

    private var searched = false
    private var lower = false

    /**
     * Fills [corners] from [pixels], whose rows start [stride] apart, scaled by [upX] and [upY],
     * with at most [share] of the screen. After the first time each call searches one half of the
     * picture, the upper and the lower in turn, and goes by its last look at the other.
     */
    fun find(pixels: IntBuffer, stride: Int, upX: Float, upY: Float, share: Float) {
        val middle = down / 2
        if (!searched || !lower) score(pixels, stride, 0, middle)
        if (!searched || lower) score(pixels, stride, middle, down)
        searched = true
        lower = !lower
        counts.fill(0)
        for (s in scores) counts[s]++
        val from = scoreToDraw(counts, (share * scores.size).toInt())
        // Where not all the detail is drawn, tiles near the limit fade in, so a line does not go from sharp to soft at once.
        val full = from + (from - WORTH_DRAWING) / 2
        used = 0
        for (y in 0 until down) {
            var x = 0
            while (x < across) {
                if (scores[y * across + x] < from) {
                    x++
                    continue
                }
                val start = x
                val a = opacity(x, y, from, full)
                val b = opacity(x, y + 1, from, full)
                var c = opacity(x + 1, y, from, full)
                var d = opacity(x + 1, y + 1, from, full)
                x++
                if (a and b and c and d == OPAQUE) {
                    while (x < across && scores[y * across + x] >= from) {
                        c = opacity(x + 1, y, from, full)
                        d = opacity(x + 1, y + 1, from, full)
                        if (c and d != OPAQUE) break
                        x++
                    }
                    c = OPAQUE
                    d = OPAQUE
                }
                add(start * TILE * upX, y * TILE * upY, x * TILE * upX, (y + 1) * TILE * upY, a, b, c, d)
            }
        }
    }

    /** The cover at the corner where column [x] and row [y] of tiles start, by the worst tile that meets there. */
    private fun opacity(x: Int, y: Int, from: Int, full: Int): Int {
        var worst = 0
        for (ty in maxOf(y - 1, 0)..minOf(y, down - 1)) {
            for (tx in maxOf(x - 1, 0)..minOf(x, across - 1)) worst = maxOf(worst, scores[ty * across + tx])
        }
        if (worst >= full) return OPAQUE
        val part = (worst - from + 1).coerceAtLeast(0) * 255 / (full - from + 1)
        return part shl 24 or 0xFFFFFF
    }

    /** Scores the rows of tiles from [first] up to [last]. */
    private fun score(pixels: IntBuffer, stride: Int, first: Int, last: Int) {
        scores.fill(0, first * across, last * across)
        val top = first * TILE
        val bottom = minOf(last * TILE, height)
        if (top >= bottom) return
        read(pixels, maxOf(top - 1, 0) * stride, above)
        read(pixels, top * stride, here)
        for (y in top until bottom) {
            if (y + 1 < height) read(pixels, (y + 1) * stride, below) else here.copyInto(below)
            val a = above
            val h = here
            val b = below
            var tile = y / TILE * across
            // The neighbours are carried along, since this runs over every pixel of every frame.
            // Past the sides the picture is taken to go on as it was.
            var mid = h[0]
            var left = 2 * mid - h[1]
            var x = 0
            while (x < width) {
                val end = minOf(x + TILE, width)
                var worst = scores[tile] * 3
                while (x < end) {
                    val right = if (x + 1 < width) h[x + 1] else 2 * mid - left
                    val twice = 2 * mid
                    val sideways = abs(left + right - twice)
                    if (sideways > worst) worst = sideways
                    val upright = abs(a[x] + b[x] - twice)
                    if (upright > worst) worst = upright
                    left = mid
                    mid = right
                    x++
                }
                scores[tile++] = minOf(worst / 3, 255)
            }
            above = h
            here = b
            below = a
        }
    }

    /** Reads a row as red, twice green and blue together. */
    private fun read(pixels: IntBuffer, at: Int, into: IntArray) {
        pixels.position(at)
        pixels.get(row, 0, width)
        for (x in 0 until width) {
            val c = row[x]
            into[x] = (c and 0xFF) + (c ushr 7 and 0x1FE) + (c ushr 16 and 0xFF)
        }
    }

    private fun add(left: Float, top: Float, right: Float, bottom: Float, a: Int, b: Int, c: Int, d: Int) {
        if (used + 12 > corners.size) {
            corners = corners.copyOf(corners.size * 2)
            cover = cover.copyOf(corners.size / 2)
        }
        corner(left, top, a)
        corner(right, top, c)
        corner(left, bottom, b)
        corner(right, top, c)
        corner(right, bottom, d)
        corner(left, bottom, b)
    }

    private fun corner(x: Float, y: Float, opacity: Int) {
        cover[used / 2] = opacity
        corners[used++] = x
        corners[used++] = y
    }
}
