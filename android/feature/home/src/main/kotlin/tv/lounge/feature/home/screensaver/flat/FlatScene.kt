package tv.lounge.feature.home.screensaver.flat

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.sin

/** The theme's colours as a flat scene uses them, as ARGB. */
internal class FlatColors(val velvet: Int, val horizon: Int, val curtain: Int, val houselight: Int, val ember: Int, val signal: Int, val dust: Int)

/**
 * A scene drawn with plain shapes at the window's own size, which any TV can do. One is made for
 * a size and a theme, and drawn on one thread.
 */
internal abstract class FlatScene(protected val c: FlatColors, protected val width: Int, protected val height: Int) {
    /** The width of the screen where its height is one. */
    protected val wide = width.toFloat() / height

    /** Draws the whole frame at [time], in seconds. */
    abstract fun draw(canvas: Canvas, time: Float)

    protected fun fill(color: Int = Color.BLACK) = Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = color }

    protected fun line(color: Int, thick: Float) = fill(color).apply {
        style = Paint.Style.STROKE
        strokeWidth = thick
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
}

/** [a] turning into [b] as [t] goes from 0 to 1. */
internal fun mix(a: Int, b: Int, t: Float): Int {
    fun part(shift: Int): Int {
        val from = a ushr shift and 0xFF
        return (from + ((b ushr shift and 0xFF) - from) * t).toInt().coerceIn(0, 255) shl shift
    }
    return part(24) or part(16) or part(8) or part(0)
}

internal fun Int.alpha(a: Float): Int = (a * 255).toInt().coerceIn(0, 255) shl 24 or (this and 0xFFFFFF)

internal fun Int.darker(by: Float): Int = mix(this, Color.BLACK, by)

/** A number from 0 to 1 that is always the same for [i]. */
internal fun pick(i: Int): Float {
    val s = sin(i * 12.9898f + 4.1f) * 43758.547f
    return s - floor(s)
}

internal const val TURN = 6.2831855f

/** A star with [points] points round the origin. */
internal fun star(points: Int, outer: Float, inner: Float): Path = Path().apply {
    for (i in 0 until points * 2) {
        val r = if (i % 2 == 0) outer else inner
        val a = TURN * i / (points * 2) - TURN / 4
        if (i == 0) moveTo(r * cos(a), r * sin(a)) else lineTo(r * cos(a), r * sin(a))
    }
    close()
}
