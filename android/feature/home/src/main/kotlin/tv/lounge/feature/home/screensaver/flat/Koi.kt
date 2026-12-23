package tv.lounge.feature.home.screensaver.flat

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt

/** Koi seen from above, gliding under lily pads. */
internal class Koi(c: FlatColors, width: Int, height: Int) : FlatScene(c, width, height) {
    private val water = mix(mix(c.horizon, c.signal, 0.13f), c.velvet, 0.25f)
    private val white = mix(c.houselight, 0xFFFFFFFF.toInt(), 0.62f)
    private val red = mix(c.ember, c.houselight, 0.18f)
    private val ink = mix(c.velvet, 0xFF000000.toInt(), 0.35f)
    private val gold = mix(c.houselight, c.ember, 0.22f)
    private val leaf = mix(c.signal, c.velvet, 0.52f)
    private val paint = fill()
    private val vein = line(leaf, 0.0022f)
    private val ring = line(white, 0.002f)
    private val path = Path()

    /** A patch of colour on a back, from [from] to [to] along it, leaning to [side]. */
    private class Patch(val from: Float, val to: Float, val side: Float, val size: Float, val color: Int)

    /** A fish and the figure of eight it swims. */
    private class Fish(val x: Float, val y: Float, val ax: Float, val ay: Float, val tilt: Float, val rate: Float, val phase: Float, val long: Float, val body: Int, val patches: List<Patch>)

    private val shoal = listOf(
        Fish(0.45f, 0.42f, 0.40f, 0.17f, 0.35f, 0.115f, 0.4f, 0.34f, white, listOf(Patch(0.02f, 0.2f, 0f, 0.8f, red), Patch(0.3f, 0.58f, 0.3f, 1f, red), Patch(0.7f, 0.86f, -0.2f, 1f, red))),
        Fish(0.75f, 0.62f, 0.60f, 0.16f, -0.25f, -0.088f, 2.2f, 0.29f, gold, listOf(Patch(0.24f, 0.42f, -0.4f, 0.5f, mix(gold, red, 0.5f)))),
        Fish(1.15f, 0.45f, 0.50f, 0.22f, 0.15f, 0.1f, 3.6f, 0.36f, white, listOf(Patch(0.16f, 0.44f, 0.2f, 1f, red), Patch(0.4f, 0.52f, -0.5f, 0.5f, ink), Patch(0.62f, 0.8f, 0.1f, 1f, red), Patch(0.8f, 0.9f, 0.3f, 0.6f, ink))),
        Fish(0.35f, 0.7f, 0.28f, 0.1f, 0.1f, 0.13f, 5.1f, 0.21f, mix(ink, c.dust, 0.42f), listOf(Patch(0.1f, 0.26f, 0.2f, 0.7f, red))),
        Fish(1.3f, 0.7f, 0.38f, 0.13f, -0.4f, 0.12f, 1.1f, 0.24f, red, listOf(Patch(0.5f, 0.7f, 0f, 0.6f, white))),
    )

    private val bones = 18
    private val sx = FloatArray(bones + 1)
    private val sy = FloatArray(bones + 1)
    private val nx = FloatArray(bones + 1)
    private val ny = FloatArray(bones + 1)

    private val girth = floatArrayOf(0.046f, 0.078f, 0.092f, 0.097f, 0.103f, 0.102f, 0.095f, 0.083f, 0.068f, 0.052f, 0.038f, 0.027f, 0.021f)

    /** Half the body's width at [s] along it, for a body one long. */
    private fun girth(s: Float): Float {
        val at = s.coerceIn(0f, 1f) * (girth.size - 1)
        val i = at.toInt().coerceAtMost(girth.size - 2)
        return girth[i] + (girth[i + 1] - girth[i]) * (at - i)
    }

    override fun draw(canvas: Canvas, time: Float) {
        canvas.drawColor(water)
        canvas.scale(height.toFloat(), height.toFloat())
        rings(canvas, time)
        // Shadows on the pond's floor, all below every fish.
        for (f in shoal) {
            spine(f, time)
            canvas.save()
            canvas.translate(0.035f, 0.055f)
            paint.color = mix(water, 0xFF000000.toInt(), 0.24f)
            body(f, 0.95f)
            canvas.drawPath(path, paint)
            tail(canvas, f, time)
            canvas.restore()
        }
        for (f in shoal) fish(canvas, f, time)
        pads(canvas, time)
    }

    private fun placeX(f: Fish, t: Float) = f.x + f.ax * sin(t) * cos(f.tilt) - f.ay * sin(2f * t) * sin(f.tilt)

    private fun placeY(f: Fish, t: Float) = f.y + f.ax * sin(t) * sin(f.tilt) + f.ay * sin(2f * t) * cos(f.tilt)

    /** Lays the body along the way the fish has come, with the swing of its tail. */
    private fun spine(f: Fish, time: Float) {
        val back = if (f.rate > 0f) -1f else 1f
        var t = time * f.rate + f.phase
        val step = f.long / bones
        sx[0] = placeX(f, t)
        sy[0] = placeY(f, t)
        for (i in 1..bones) {
            val dx = placeX(f, t + 0.001f) - placeX(f, t)
            val dy = placeY(f, t + 0.001f) - placeY(f, t)
            t += back * step * 0.001f / sqrt(dx * dx + dy * dy).coerceAtLeast(1e-6f)
            sx[i] = placeX(f, t)
            sy[i] = placeY(f, t)
        }
        sides()
        for (i in 0..bones) {
            val s = i / bones.toFloat()
            val swing = f.long * (0.012f + 0.075f * s * s) * sin(time * 2.6f + 7f * f.phase - 4.2f * s)
            sx[i] += nx[i] * swing
            sy[i] += ny[i] * swing
        }
        sides()
    }

    private fun sides() {
        for (i in 0..bones) {
            val a = maxOf(i - 1, 0)
            val b = minOf(i + 1, bones)
            val dx = sx[b] - sx[a]
            val dy = sy[b] - sy[a]
            val d = sqrt(dx * dx + dy * dy).coerceAtLeast(1e-6f)
            nx[i] = -dy / d
            ny[i] = dx / d
        }
    }

    private val px = FloatArray(2 * bones + 3)
    private val py = FloatArray(2 * bones + 3)

    /** Makes [path] a closed curve that runs smoothly past the first [n] of [px] and [py]. */
    private fun smooth(n: Int) {
        path.rewind()
        path.moveTo((px[n - 1] + px[0]) / 2, (py[n - 1] + py[0]) / 2)
        for (i in 0 until n) {
            val k = (i + 1) % n
            path.quadTo(px[i], py[i], (px[i] + px[k]) / 2, (py[i] + py[k]) / 2)
        }
        path.close()
    }

    private fun body(f: Fish, size: Float) {
        val e = f.long * size
        var n = 0
        for (i in 0..bones) {
            val g = girth(i / bones.toFloat()) * e
            px[n] = sx[i] + nx[i] * g
            py[n++] = sy[i] + ny[i] * g
        }
        for (i in bones downTo 0) {
            val g = girth(i / bones.toFloat()) * e
            px[n] = sx[i] - nx[i] * g
            py[n++] = sy[i] - ny[i] * g
        }
        // A round nose ahead of the first bone.
        px[n] = sx[0] + (sx[0] - sx[1]) * 0.9f
        py[n++] = sy[0] + (sy[0] - sy[1]) * 0.9f
        smooth(n)
    }

    private fun tail(canvas: Canvas, f: Fish, time: Float) {
        val x = sx[bones - 1]
        val y = sy[bones - 1]
        val dx = (sx[bones] - sx[bones - 1]) * bones
        val dy = (sy[bones] - sy[bones - 1]) * bones
        val lag = 0.1f * sin(time * 2.6f + 7f * f.phase - 5.4f)
        for (side in intArrayOf(-1, 1)) {
            val ox = nx[bones] * side
            val oy = ny[bones] * side
            val tx = x + 0.3f * dx + (0.115f * side + lag) * f.long * nx[bones]
            val ty = y + 0.3f * dy + (0.115f * side + lag) * f.long * ny[bones]
            path.rewind()
            path.moveTo(x + ox * 0.018f * f.long, y + oy * 0.018f * f.long)
            path.quadTo(x + 0.12f * dx + ox * 0.1f * f.long, y + 0.12f * dy + oy * 0.1f * f.long, tx, ty)
            path.quadTo(x + 0.2f * dx + ox * 0.02f * f.long, y + 0.2f * dy + oy * 0.02f * f.long, x - ox * 0.012f * f.long, y - oy * 0.012f * f.long)
            path.close()
            canvas.drawPath(path, paint)
        }
    }

    private fun fin(canvas: Canvas, f: Fish, at: Float, side: Int, size: Float, beat: Float) {
        val i = (at * bones).toInt()
        val s = i / bones.toFloat()
        val rootX = sx[i] + nx[i] * side * girth(s) * f.long * 0.8f
        val rootY = sy[i] + ny[i] * side * girth(s) * f.long * 0.8f
        // Back along the body, and out from it.
        val bx = ny[i]
        val by = -nx[i]
        val out = 0.75f + 0.25f * beat
        val l = size * f.long
        val tipX = rootX + (bx * 0.75f + nx[i] * side * out) * l
        val tipY = rootY + (by * 0.75f + ny[i] * side * out) * l
        path.rewind()
        path.moveTo(rootX - bx * 0.2f * l, rootY - by * 0.2f * l)
        path.quadTo(rootX + nx[i] * side * out * l, rootY + ny[i] * side * out * l, tipX, tipY)
        path.quadTo(rootX + bx * 0.95f * l, rootY + by * 0.95f * l, rootX + bx * 0.35f * l, rootY + by * 0.35f * l)
        path.close()
        canvas.drawPath(path, paint)
    }

    private fun fish(canvas: Canvas, f: Fish, time: Float) {
        spine(f, time)
        paint.color = mix(f.body, water, 0.42f)
        tail(canvas, f, time)
        val beat = sin(time * 1.3f + f.phase)
        for (side in intArrayOf(-1, 1)) {
            fin(canvas, f, 0.28f, side, 0.17f, beat * side)
            fin(canvas, f, 0.62f, side, 0.085f, -beat * side)
        }
        paint.color = f.body
        body(f, 1f)
        canvas.drawPath(path, paint)
        for (p in f.patches) patch(canvas, f, p)
        // The fin along the back, and the eyes.
        paint.color = mix(f.body, water, 0.34f)
        path.rewind()
        val a = (0.34f * bones).toInt()
        val b = (0.66f * bones).toInt()
        path.moveTo(sx[a], sy[a])
        for (i in a..b) {
            val k = (i - a) / (b - a).toFloat()
            val o = 0.028f * f.long * sin(k * 3.14f) * (0.6f + 0.4f * beat)
            path.lineTo(sx[i] + nx[i] * o, sy[i] + ny[i] * o)
        }
        for (i in b downTo a) path.lineTo(sx[i] - nx[i] * 0.004f * f.long, sy[i] - ny[i] * 0.004f * f.long)
        path.close()
        canvas.drawPath(path, paint)
        paint.color = ink
        for (side in intArrayOf(-1, 1)) canvas.drawCircle(sx[1] + nx[1] * side * 0.066f * f.long, sy[1] + ny[1] * side * 0.066f * f.long, 0.0115f * f.long, paint)
    }

    private fun patch(canvas: Canvas, f: Fish, p: Patch) {
        val n = 9
        for (k in 0 until 2 * n) {
            val u = (if (k < n) k + 0.5f else 2 * n - k - 0.5f) / n
            val s = p.from + (p.to - p.from) * u
            val i = (s * bones).toInt().coerceIn(0, bones - 1)
            val t = s * bones - i
            val round = sqrt((1f - (2f * u - 1f) * (2f * u - 1f)).coerceAtLeast(0f)) * (1f + 0.16f * sin(9f * u + 20f * p.from))
            // Never past the body's own edge.
            val o = girth(s) * f.long * (p.side + (if (k < n) 1f else -1f) * p.size * round * 1.1f).coerceIn(-0.97f, 0.97f)
            px[k] = sx[i] + (sx[i + 1] - sx[i]) * t + nx[i] * o
            py[k] = sy[i] + (sy[i + 1] - sy[i]) * t + ny[i] * o
        }
        smooth(2 * n)
        paint.color = p.color
        canvas.drawPath(path, paint)
    }

    private fun rings(canvas: Canvas, time: Float) {
        for (i in 0 until 4) {
            val span = 9f + 1.7f * i
            val turn = time / span + 0.27f * i
            val age = turn - turn.toInt()
            val n = turn.toInt() * 7 + i * 31
            val x = pick(n) * wide
            val y = 0.1f + 0.75f * pick(n + 5)
            for (k in 0..2) {
                val r = age * 0.3f - 0.035f * k
                if (r <= 0f) continue
                ring.color = mix(water, white, 0.3f * (1f - age) * (1f - 0.28f * k))
                canvas.drawCircle(x, y, r, ring)
            }
        }
    }

    private class Pad(val x: Float, val y: Float, val r: Float, val turn: Float, val flower: Boolean = false)

    private val lilies = listOf(
        Pad(0.06f, 0.14f, 0.125f, 40f), Pad(0.235f, 0.055f, 0.085f, 160f, flower = true), Pad(0.03f, 0.9f, 0.14f, 300f), Pad(0.2f, 0.97f, 0.07f, 80f),
        Pad(1.68f, 0.82f, 0.16f, 210f, flower = true), Pad(1.5f, 0.95f, 0.095f, 20f), Pad(1.72f, 0.12f, 0.1f, 120f), Pad(1.02f, 0.03f, 0.075f, 250f), Pad(0.8f, 0.93f, 0.06f, 0f),
    )

    private val smoothly = Paint(Paint.FILTER_BITMAP_FLAG)
    /** Each pad drawn once, since only its place and turn change. */
    private val pictures = lilies.mapIndexed { i, p ->
        val side = ceil(2 * p.r * height).toInt() + 4
        Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888).also { b ->
            val canvas = Canvas(b)
            canvas.translate(side / 2f, side / 2f)
            canvas.scale(height.toFloat(), height.toFloat())
            val tone = mix(leaf, c.velvet, 0.22f * pick(i))
            paint.color = tone
            canvas.drawArc(-p.r, -p.r, p.r, p.r, 14f, 332f, true, paint)
            vein.color = mix(tone, c.signal, 0.32f)
            for (k in 0 until 9) {
                val a = 0.45f + k * (TURN - 0.9f) / 8f
                canvas.drawLine(0f, 0f, 0.84f * p.r * cos(a), 0.84f * p.r * sin(a), vein)
            }
            if (p.flower) flower(canvas, 0.52f * p.r)
        }
    }

    private fun pads(canvas: Canvas, time: Float) {
        for ((i, p) in lilies.withIndex()) {
            val x = p.x * wide / 1.7778f + 0.006f * sin(time * 0.21f + i)
            val y = p.y + 0.005f * cos(time * 0.17f + 2f * i)
            canvas.save()
            canvas.translate(x, y)
            canvas.rotate(p.turn + 2.5f * sin(time * 0.13f + i))
            paint.color = 0xFF000000.toInt().alpha(0.2f)
            canvas.save()
            canvas.rotate(-p.turn)
            canvas.translate(0.012f, 0.018f)
            canvas.rotate(p.turn)
            canvas.drawArc(-p.r, -p.r, p.r, p.r, 14f, 332f, true, paint)
            canvas.restore()
            val b = pictures[i]
            canvas.scale(1f / height, 1f / height)
            canvas.drawBitmap(b, -b.width / 2f, -b.height / 2f, smoothly)
            canvas.restore()
        }
    }

    private fun flower(canvas: Canvas, r: Float) {
        for (layer in 0..1) for (k in 0 until 8) {
            canvas.save()
            canvas.rotate(45f * k + 22.5f * layer)
            val l = r * (1f - 0.3f * layer)
            paint.color = mix(white, c.ember, if (layer == 0) 0.42f else 0.18f)
            path.rewind()
            path.moveTo(0f, 0f)
            path.quadTo(0.32f * l, 0.5f * l, 0f, l)
            path.quadTo(-0.32f * l, 0.5f * l, 0f, 0f)
            path.close()
            canvas.drawPath(path, paint)
            canvas.restore()
        }
        paint.color = c.houselight
        canvas.drawCircle(0f, 0f, 0.2f * r, paint)
    }
}
