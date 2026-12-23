package tv.lounge.feature.home.screensaver.flat

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import kotlin.math.pow

/** A soft pool of coloured light, falling off from its middle as the still field's does. */
internal class Pool(private val reach: Float, private val falloff: Float) {
    private val paint = Paint().apply { isDither = true }
    private val place = Matrix()
    private var color = 0
    private var gradient: RadialGradient? = null

    fun draw(canvas: Canvas, x: Float, y: Float, rx: Float, ry: Float, color: Int, alpha: Float) {
        if (alpha <= 0.004f || rx <= 0f || ry <= 0f) return
        val g = gradient?.takeIf { this.color == color } ?: made(color)
        place.setScale(rx, ry)
        place.postTranslate(x, y)
        g.setLocalMatrix(place)
        paint.shader = g
        paint.alpha = (alpha * 255).toInt().coerceIn(0, 255)
        canvas.drawRect(x - rx * reach, y - ry * reach, x + rx * reach, y + ry * reach, paint)
    }

    private fun made(color: Int): RadialGradient {
        val steps = 9
        val at = FloatArray(steps) { it / (steps - 1f) }
        val colors = IntArray(steps) { color.alpha((1f - at[it]).pow(falloff)) }
        this.color = color
        return RadialGradient(0f, 0f, reach, colors, at, Shader.TileMode.CLAMP).also { gradient = it }
    }
}

/** Dims what is drawn to [level], from 0 to 1. */
internal fun dim(canvas: Canvas, level: Float) {
    val black = ((1f - level) * 255).toInt().coerceIn(0, 255)
    if (black > 0) canvas.drawColor(Color.argb(black, 0, 0, 0))
}
