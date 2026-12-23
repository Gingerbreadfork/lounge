package tv.lounge.feature.home.screensaver.flat

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.sin

private const val WHITE = 0xFFFFFFFF.toInt()

/** Lounge's sofa drifting from edge to edge, a new colour at every bump and a party in the corner. */
internal class Bounce(c: FlatColors, width: Int, height: Int) : FlatScene(c, width, height) {
    private val ground = mix(c.velvet, 0xFF000000.toInt(), 0.25f)
    private val paint = fill()
    /** The sofa's colours, each as its lit side and its shaded side. The first pair is the mark's own. */
    private val coats = listOf(
        mix(c.houselight, WHITE, 0.28f) to c.ember,
        mix(c.signal, WHITE, 0.45f) to mix(c.signal, c.curtain, 0.38f),
        mix(c.dust, WHITE, 0.45f) to mix(mix(c.dust, c.ember, 0.3f), c.curtain, 0.25f),
        mix(c.houselight, WHITE, 0.6f) to mix(c.houselight, c.ember, 0.25f),
        mix(c.ember, WHITE, 0.5f) to mix(c.ember, c.curtain, 0.4f),
    )
    private val across = 0.3f
    /** Screen heights for one unit of the mark's drawing, which the shapes below are measured in. */
    private val unit = across / 1455f
    private val down = 789f * unit
    private val roomX = wide - across
    private val roomY = 1f - down
    // Eleven crossings of the height take as long as seven of the width, and then it meets a corner.
    private val spanX = 13.2f
    private val spanY = spanX * 7f / 11f
    private val starShape = star(4, 1f, 0.34f)

    private fun round(x: Float, y: Float, x2: Float, y2: Float, r: Float) = Path().apply { addRoundRect(x, y, x2, y2, r, r, Path.Direction.CW) }

    /** The sofa in each of its coats. */
    private val sofas = coats.map { (light, shade) -> picture(light, shade) }
    private val smoothly = Paint(Paint.FILTER_BITMAP_FLAG)
    private val glows = coats.map { Pool(reach = 1f, falloff = 1.7f) }

    private fun picture(light: Int, shade: Int): Bitmap {
        val scale = unit * height
        val b = Bitmap.createBitmap(ceil(1455f * scale).toInt() + 4, ceil(789f * scale).toInt() + 4, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(b)
        canvas.translate(2f, 2f)
        canvas.scale(scale, scale)
        val brush = fill()
        val deep = mix(shade, 0xFF000000.toInt(), 0.32f)
        val middle = mix(light, shade, 0.5f)
        fun part(path: Path, x: Float, y: Float, x2: Float, y2: Float, vararg colors: Int) {
            brush.shader = LinearGradient(x, y, x2, y2, colors, null, Shader.TileMode.CLAMP)
            canvas.drawPath(path, brush)
        }
        val wood = mix(c.houselight, c.curtain, 0.38f)
        val leg = Path().apply {
            moveTo(150f, 650f)
            lineTo(272f, 650f)
            lineTo(206f, 768f)
            quadTo(194f, 789f, 170f, 789f)
            quadTo(132f, 789f, 135f, 756f)
            close()
        }
        val otherLeg = Path(leg).apply { transform(Matrix().apply { setScale(-1f, 1f, 727.5f, 0f) }) }
        for (l in listOf(leg, otherLeg)) part(l, 0f, 670f, 0f, 789f, wood.darker(0.45f), wood)

        part(round(198f, 0f, 1257f, 620f, 195f), 330f, 0f, 800f, 560f, light, mix(light, shade, 0.7f), shade)
        // The back falls into shadow behind the seat.
        part(round(198f, 0f, 1257f, 620f, 195f), 0f, 210f, 0f, 420f, deep.alpha(0f), deep.alpha(0.75f))
        part(round(120f, 480f, 1335f, 673f, 40f), 0f, 590f, 0f, 673f, deep, mix(deep, shade, 0.6f))
        for (side in 0..1) {
            canvas.save()
            if (side == 1) canvas.scale(-1f, 1f, 727.5f, 0f)
            part(round(0f, 249f, 288f, 670f, 138f), 60f, 249f, 288f, 520f, light, middle, deep)
            canvas.restore()
        }
        val seat = Path().apply {
            moveTo(320f, 397f)
            quadTo(727f, 360f, 1135f, 397f)
            cubicTo(1200f, 404f, 1238f, 442f, 1238f, 497f)
            cubicTo(1238f, 560f, 1200f, 600f, 1130f, 600f)
            lineTo(325f, 600f)
            cubicTo(255f, 600f, 214f, 560f, 214f, 497f)
            cubicTo(214f, 442f, 255f, 404f, 320f, 397f)
            close()
        }
        part(seat, 560f, 378f, 640f, 610f, mix(light, WHITE, 0.12f), middle, shade)
        for (side in 0..1) {
            val x = if (side == 0) 0f else 1251f
            part(round(x, 275f, x + 204f, 670f, 100f), x + 60f, 275f, x + 140f, 670f, light, middle, shade)
        }
        return b
    }

    /** From 0 to 1 and back, a crossing for each whole number. */
    private fun fold(t: Float): Float {
        val m = t - 2f * floor(t / 2f)
        return if (m > 1f) 2f - m else m
    }

    private fun bumps(time: Float) = floor(time / spanX).toInt() + floor(time / spanY).toInt()

    override fun draw(canvas: Canvas, time: Float) {
        // Starts part way along, so the first corner is not at once.
        val t = time + 4.7f
        canvas.drawColor(ground)
        canvas.scale(height.toFloat(), height.toFloat())
        sofa(canvas, t)
        party(canvas, t)
    }

    private fun sofa(canvas: Canvas, t: Float) {
        val tx = t / spanX
        val ty = t / spanY
        val sinceX = (tx - floor(tx)) * spanX
        val sinceY = (ty - floor(ty)) * spanY
        val x = roomX * fold(tx)
        val y = roomY * fold(ty)
        val coat = Math.floorMod(bumps(t), coats.size)
        // The colour washes in over the one before.
        val since = minOf(sinceX, sinceY)
        val fresh = (since / 0.35f).coerceAtMost(1f)
        val before = Math.floorMod(bumps(t - since - 0.05f), coats.size)
        for ((i, share) in listOf(before to 1f - fresh, coat to fresh)) {
            glows[i].draw(canvas, x + across / 2, y + down / 2, 0.46f, 0.36f, coats[i].second, 0.2f * share)
        }
        canvas.save()
        canvas.translate(x, y)
        // It gives a little against the edge it met, and springs back.
        val giveX = give(sinceX)
        val giveY = give(sinceY)
        canvas.scale(1f - giveX + 0.5f * giveY, 1f - giveY + 0.5f * giveX, if (fold(tx) < 0.5f) 0f else across, if (fold(ty) < 0.5f) 0f else down)
        canvas.scale(1f / height, 1f / height)
        if (fresh < 1f) canvas.drawBitmap(sofas[before], -2f, -2f, smoothly)
        smoothly.alpha = (255 * fresh).toInt()
        canvas.drawBitmap(sofas[coat], -2f, -2f, smoothly)
        smoothly.alpha = 255
        canvas.restore()
    }

    private fun give(since: Float) = if (since > 1f) 0f else 0.085f * sin(since * TURN / 0.5f) * exp(-6f * since)

    private fun part(canvas: Canvas, path: Path, color: Int) {
        paint.color = color
        canvas.drawPath(path, paint)
    }

    /** Paper stars thrown out of the corner it has just met. */
    private fun party(canvas: Canvas, t: Float) {
        val round = spanX * 7f
        val n = floor(t / round)
        val since = t - n * round
        if (n < 1f || since > 4.5f) return
        val left = fold(n * 7f) < 0.5f
        val top = fold(n * 11f) < 0.5f
        for (i in 0 until 46) {
            val speed = 0.35f + 0.75f * pick(i)
            val slow = (1f - 1f / (1f + 1.6f * since)) / 1.6f
            val dx = speed * (0.25f + pick(i + 50)) * slow * 2f
            val dy = speed * (0.25f + pick(i + 90)) * slow * 1.6f
            val x = if (left) dx else wide - dx
            val y = (if (top) dy else 1f - dy) + 0.05f * since * since
            canvas.save()
            canvas.translate(x, y)
            canvas.rotate(200f * since * (pick(i + 7) - 0.5f) + 90f * i)
            val size = (0.007f + 0.012f * pick(i + 20)) * (1f - since / 4.5f)
            canvas.scale(size * (0.3f + 0.7f * abs(sin(3f * since + i))), size)
            part(canvas, starShape, if (i % 2 == 0) coats[i % coats.size].first else coats[i % coats.size].second)
            canvas.restore()
        }
    }
}
