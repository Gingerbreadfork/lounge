package tv.lounge.feature.home.screensaver.flat

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.sin

/** A picture palace's wall of gilded fans, lit by lamps that sweep across it. */
internal class Deco(c: FlatColors, width: Int, height: Int) : FlatScene(c, width, height) {
    private val gold = mix(c.houselight, c.ember, 0.12f)
    private val ground = mix(c.velvet, c.horizon, 0.45f)
    /** A fan's radius in pixels. */
    private val r = height * 0.172f
    private val rows = ceil(height / (r / 2)).toInt() + 2
    private val columns = ceil(width / (2 * r)).toInt() + 2
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG)

    /** One fan as it shows between the two below it, lit. */
    private val lit = Bitmap.createBitmap(ceil(2 * r).toInt() + 2, ceil(r).toInt() + 2, Bitmap.Config.ARGB_8888).also { b ->
        val canvas = Canvas(b)
        canvas.translate(r + 1, r + 1)
        canvas.clipPath(shown())
        fan(canvas, 1f)
    }
    /** The whole wall with its lamps off. */
    private val dark = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also { b ->
        val canvas = Canvas(b)
        canvas.drawColor(ground)
        each { x, y, _ ->
            canvas.save()
            canvas.translate(x, y)
            canvas.clipPath(shown())
            fan(canvas, 0f)
            canvas.restore()
        }
    }

    private inline fun each(block: (Float, Float, Int) -> Unit) {
        for (j in 0..rows) for (i in 0..columns) {
            block((2 * i - if (j % 2 == 0) 0 else 1) * r, j * r / 2, j * 100 + i)
        }
    }

    /** The part of a fan that the row below leaves to be seen. */
    private fun shown() = Path().apply {
        addCircle(0f, 0f, r, Path.Direction.CW)
        op(Path().apply { addRect(-r, 0f, r, r, Path.Direction.CW) }, Path.Op.DIFFERENCE)
        for (side in intArrayOf(-1, 1)) op(Path().apply { addCircle(side * r, r / 2, r, Path.Direction.CW) }, Path.Op.DIFFERENCE)
    }

    private fun fan(canvas: Canvas, light: Float) {
        val fill = fill()
        val base = mix(ground, c.curtain, 0.5f)
        for (k in 0..4) {
            fill.color = mix(mix(base, ground, if (k % 2 == 0) 0f else 0.8f), gold, light * (0.10f + 0.07f * k))
            canvas.drawCircle(0f, 0f, r * (1f - 0.19f * k), fill)
        }
        val stroke = line(mix(mix(base, gold, 0.24f), mix(gold, Color.WHITE, 0.12f), light), r * 0.014f)
        for (k in 0..4) {
            stroke.strokeWidth = r * if (k == 0) 0.034f else 0.014f
            canvas.drawCircle(0f, 0f, r * (0.985f - 0.19f * k), stroke)
        }
        stroke.strokeWidth = r * 0.012f
        for (k in 1..11) {
            val a = -TURN / 2 * k / 12
            canvas.drawLine(r * 0.42f * cos(a), r * 0.42f * sin(a), r * 0.79f * cos(a), r * 0.79f * sin(a), stroke)
        }
    }

    override fun draw(canvas: Canvas, time: Float) {
        canvas.drawBitmap(dark, 0f, 0f, paint)
        val ax = wide * (0.45f + 0.5f * sin(time * 0.17f))
        val ay = 0.45f + 0.4f * sin(time * 0.23f + 1f)
        val bx = wide * (0.5f + 0.5f * sin(time * 0.13f + 2.6f))
        val by = 0.5f + 0.45f * cos(time * 0.19f)
        each { x, y, id ->
            val u = x / height
            val v = (y - 0.6f * r) / height
            val near = 1.0f * exp(-((u - ax) * (u - ax) + (v - ay) * (v - ay)) * 9f) + 0.8f * exp(-((u - bx) * (u - bx) + (v - by) * (v - by)) * 12f)
            // Each fan catches the light at an angle of its own.
            val own = 0.72f + 0.28f * sin(time * 0.6f + 6f * pick(id) + 5f * u)
            val a = (near * own * 0.95f).coerceAtMost(0.92f)
            if (a > 0.012f) {
                paint.alpha = (a * 255).toInt()
                canvas.drawBitmap(lit, x - r - 1, y - r - 1, paint)
                paint.alpha = 255
            }
        }
    }
}
