package tv.lounge.feature.home.screensaver.flat

import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

/** A paper boat on cardboard waves that slide to and fro, under a moon and stars on threads. */
internal class ToyTheatre(c: FlatColors, width: Int, height: Int) : FlatScene(c, width, height) {
    private val night = mix(c.velvet, c.horizon, 0.5f)
    private val sea = mix(c.signal, c.horizon, 0.25f)
    private val card = mix(c.houselight, 0xFFFFFFFF.toInt(), 0.45f)
    private val paint = fill()
    private val thread = line(mix(night, c.dust, 0.55f), 0.0016f)
    private val shadow = line(0xFF000000.toInt(), 0.01f)
    private val edge = line(card, 0.0022f)

    private val moon = Path().apply {
        addCircle(0f, 0f, 0.125f, Path.Direction.CW)
        op(Path().apply { addCircle(0.062f, -0.03f, 0.105f, Path.Direction.CW) }, Path.Op.DIFFERENCE)
    }
    private val starShape = star(5, 1f, 0.45f)
    private val cloud = Path().apply {
        addRoundRect(-0.17f, -0.045f, 0.17f, 0f, 0.022f, 0.022f, Path.Direction.CW)
        for ((x, r) in listOf(-0.09f to 0.055f, 0f to 0.082f, 0.085f to 0.06f)) op(Path().apply { addCircle(x, -0.045f, r, Path.Direction.CW) }, Path.Op.UNION)
        op(Path().apply { addRect(-1f, 0f, 1f, 1f, Path.Direction.CW) }, Path.Op.DIFFERENCE)
    }
    private val valance = Path().apply {
        val n = 15
        val step = wide / n
        moveTo(-0.1f, -0.1f)
        lineTo(-0.1f, 0.035f)
        lineTo(0f, 0.035f)
        for (i in 0 until n) quadTo((i + 0.5f) * step, 0.105f, (i + 1) * step, 0.035f)
        lineTo(wide + 0.1f, 0.035f)
        lineTo(wide + 0.1f, -0.1f)
        close()
    }

    /** A strip of card: [paint] repeats a picture of one crest, whose water line is [above] pixels down. */
    private class Wave(val y: Float, val sway: Float, val rate: Float, val phase: Float, val above: Float, val paint: Paint)

    private val waves = List(5) { i ->
        val near = i / 4f
        // A whole number of pixels, so the crests meet.
        val across = ((0.15f + 0.06f * near) * height).roundToInt()
        val crest = across.toFloat() / height
        val lift = 0.045f + 0.022f * near
        val color = mix(mix(sea, night, 0.38f), c.velvet, 0.12f + 0.72f * near)
        val above = ceil((lift + 0.03f) * height)
        val deep = above + ceil(0.21f * height)
        Wave(0.6f + 0.085f * i, 0.055f + 0.03f * near, 0.42f - 0.03f * i, 1.9f * i, above, picture(across, above, deep, color, row(crest, lift)))
    }

    /** Draws one crest of [path] with the card's shadow on what stands behind it, softer further off. */
    private fun picture(across: Int, above: Float, deep: Float, color: Int, path: Path): Paint {
        val b = Bitmap.createBitmap(across, deep.toInt(), Bitmap.Config.ARGB_8888)
        val canvas = Canvas(b)
        canvas.translate(0f, above)
        canvas.scale(height.toFloat(), height.toFloat())
        for (i in 1..3) {
            shadow.strokeWidth = 0.012f * i
            shadow.color = 0xFF000000.toInt().alpha(0.1f)
            canvas.drawPath(path, shadow)
        }
        paint.color = color
        canvas.drawPath(path, paint)
        edge.color = mix(color, card, 0.34f)
        canvas.drawPath(path, edge)
        return Paint(Paint.FILTER_BITMAP_FLAG).apply { shader = BitmapShader(b, Shader.TileMode.REPEAT, Shader.TileMode.CLAMP) }
    }

    /** A strip of card whose top is cut into crests that lean over and curl at the tip. */
    private fun row(crest: Float, lift: Float) = Path().apply {
        moveTo(-3 * crest, 1f)
        lineTo(-3 * crest, 0f)
        var x = -3 * crest
        while (x < wide + 3 * crest) {
            cubicTo(x + 0.30f * crest, 0f, x + 0.42f * crest, -lift, x + 0.78f * crest, -lift)
            cubicTo(x + 0.98f * crest, -lift, x + 1.04f * crest, -0.52f * lift, x + 0.90f * crest, -0.42f * lift)
            cubicTo(x + 0.84f * crest, -0.10f * lift, x + 0.92f * crest, 0f, x + crest, 0f)
            x += crest
        }
        lineTo(x, 1f)
        close()
    }

    override fun draw(canvas: Canvas, time: Float) {
        canvas.drawColor(night)
        canvas.scale(height.toFloat(), height.toFloat())
        val mx = 0.56f
        val my = 0.3f
        for (i in 3 downTo 1) {
            paint.color = mix(night, mix(c.horizon, c.houselight, 0.3f), 0.42f - 0.11f * i)
            canvas.drawCircle(mx, my, 0.13f + 0.115f * i + 0.004f * sin(time * 0.3f + i), paint)
        }
        for (i in 0 until 11) hangStar(canvas, i, time)
        hang(canvas, mx, my, 0.02f * sin(time * 0.37f)) {
            canvas.drawLine(-0.045f, -my, -0.045f, -0.115f, thread)
            paint.color = 0xFF000000.toInt().alpha(0.22f)
            canvas.save()
            canvas.translate(0.008f, 0.012f)
            canvas.drawPath(moon, paint)
            canvas.restore()
            paint.color = c.houselight
            canvas.drawPath(moon, paint)
        }
        cloudAt(canvas, 0.95f + 0.09f * sin(time * 0.05f), 0.24f, 1f, time)
        cloudAt(canvas, 0.2f + 0.07f * sin(time * 0.06f + 2f), 0.42f, 0.72f, time + 9f)
        cloudAt(canvas, 1.5f + 0.07f * sin(time * 0.045f + 4f), 0.4f, 0.85f, time + 5f)
        for ((i, w) in waves.withIndex()) {
            if (i == 2) boat(canvas, time)
            wave(canvas, w, time)
        }
        valance(canvas)
    }

    private inline fun hang(canvas: Canvas, x: Float, y: Float, turn: Float, block: () -> Unit) {
        canvas.save()
        canvas.translate(x, 0f)
        canvas.rotate(turn * 57.3f)
        canvas.translate(0f, y)
        block()
        canvas.restore()
    }

    private fun hangStar(canvas: Canvas, i: Int, time: Float) {
        val x = (i + 0.25f + 0.5f * pick(i)) * wide / 11
        val y = 0.12f + 0.3f * pick(i + 40)
        val size = 0.011f + 0.012f * pick(i + 80)
        if ((x - 0.56f) * (x - 0.56f) + (y - 0.3f) * (y - 0.3f) < 0.035f) return
        hang(canvas, x, y, 0.03f * sin(time * (0.5f + 0.3f * pick(i + 9)) + i)) {
            canvas.drawLine(0f, -y, 0f, -size, thread)
            // Each turns on its thread, showing its edge now and then.
            val face = cos(time * (0.25f + 0.2f * pick(i + 3)) + 2f * i)
            canvas.scale(size * (if (face < 0f) minOf(face, -0.12f) else maxOf(face, 0.12f)), size)
            paint.color = if (face > 0f) mix(card, c.houselight, 0.5f) else mix(c.houselight, night, 0.45f)
            canvas.drawPath(starShape, paint)
        }
    }

    private fun cloudAt(canvas: Canvas, x: Float, y: Float, size: Float, time: Float) {
        canvas.drawLine(x - 0.07f * size, 0f, x - 0.07f * size, y - 0.05f * size, thread)
        canvas.drawLine(x + 0.07f * size, 0f, x + 0.07f * size, y - 0.05f * size, thread)
        canvas.save()
        canvas.translate(x, y + 0.004f * sin(time * 0.4f))
        canvas.scale(size, size)
        paint.color = 0xFF000000.toInt().alpha(0.2f)
        canvas.translate(0.008f, 0.012f)
        canvas.drawPath(cloud, paint)
        canvas.translate(-0.008f, -0.012f)
        paint.color = mix(night, c.dust, 0.42f)
        canvas.drawPath(cloud, paint)
        canvas.restore()
    }

    private fun wave(canvas: Canvas, w: Wave, time: Float) {
        val x = w.sway * sin(time * w.rate + w.phase) * height - 0.2f * height
        val y = (w.y + 0.008f * cos(time * w.rate + w.phase)) * height - w.above
        canvas.save()
        canvas.scale(1f / height, 1f / height)
        canvas.translate(x, y)
        // The last of the picture's rows is plain card, and carries on to the bottom of the screen.
        canvas.drawRect(0f, 0f, width + 0.4f * height, height - y, w.paint)
        canvas.restore()
    }

    private val hull = poly(-0.105f, -0.045f, 0.105f, -0.045f, 0.062f, 0.03f, -0.062f, 0.03f)
    private val hullFold = poly(-0.105f, -0.045f, 0f, -0.012f, -0.062f, 0.03f)
    private val sail = poly(-0.052f, -0.036f, 0f, -0.125f, 0.052f, -0.036f, 0f, -0.012f)
    private val sailFold = poly(0f, -0.125f, 0.052f, -0.036f, 0f, -0.012f)

    private fun poly(vararg p: Float) = Path().apply {
        moveTo(p[0], p[1])
        for (i in 2 until p.size step 2) lineTo(p[i], p[i + 1])
        close()
    }

    private fun boat(canvas: Canvas, time: Float) {
        val x = 0.42f + 0.16f * sin(time * 0.07f)
        val ride = time * 0.62f
        canvas.save()
        canvas.translate(x, 0.695f + 0.014f * sin(ride))
        canvas.rotate(5.5f * cos(ride))
        canvas.scale(1.25f, 1.25f)
        paint.color = 0xFF000000.toInt().alpha(0.2f)
        canvas.translate(0.007f, 0.007f)
        canvas.drawPath(sail, paint)
        canvas.translate(-0.007f, -0.007f)
        paint.color = mix(card, c.ember, 0.08f)
        canvas.drawPath(sail, paint)
        paint.color = mix(card, c.velvet, 0.3f)
        canvas.drawPath(sailFold, paint)
        paint.color = c.ember
        canvas.drawPath(hull, paint)
        paint.color = mix(c.ember, c.velvet, 0.28f)
        canvas.drawPath(hullFold, paint)
        canvas.restore()
    }

    private val top = Bitmap.createBitmap(width, ceil(0.12f * height).toInt(), Bitmap.Config.ARGB_8888).also { b ->
        val canvas = Canvas(b)
        canvas.scale(height.toFloat(), height.toFloat())
        for (i in 1..3) {
            shadow.strokeWidth = 0.014f * i
            shadow.color = 0xFF000000.toInt().alpha(0.12f)
            canvas.drawPath(valance, shadow)
        }
        paint.color = mix(c.curtain, c.ember, 0.3f)
        canvas.drawPath(valance, paint)
        edge.color = mix(c.houselight, c.curtain, 0.35f)
        canvas.drawPath(valance, edge)
    }

    private fun valance(canvas: Canvas) {
        canvas.scale(1f / height, 1f / height)
        canvas.drawBitmap(top, 0f, 0f, null)
    }
}
