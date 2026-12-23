package tv.lounge.feature.home.screensaver.flat

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.sin
import kotlin.math.sqrt

/** A night train crossing a viaduct over a lake, in large pixels. */
internal class NightTrain(c: FlatColors, width: Int, height: Int) : FlatScene(c, width, height) {
    private val h = 180
    private val w = ceil(h * wide).toInt()
    private val shore = 128
    private val deck = 101
    private val loop = 640
    private val sky = mix(c.velvet, c.horizon, 0.4f)
    private val glow = mix(mix(c.horizon, c.ember, 0.34f), c.houselight, 0.1f)
    private val moonlight = mix(c.houselight, Color.WHITE, 0.5f)
    private val lamp = mix(c.houselight, c.ember, 0.1f)
    private val stone = mix(mix(c.curtain, c.dust, 0.14f), c.velvet, 0.25f)
    private val coat = mix(c.ember, c.velvet, 0.52f)
    // Unfiltered, so the pixels keep their corners.
    private val paint = Paint().apply { isFilterBitmap = false }
    private val faded = Paint(paint).apply { alpha = 105 }

    private fun bitmap(width: Int, height: Int, block: (Bitmap) -> Unit) = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also(block)

    private val bayer = intArrayOf(0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5)

    /** Which of [n] flat steps a pixel takes at [t] from 0 to 1, the steps worked into each other in a grid. */
    private fun step(t: Float, n: Int, x: Int, y: Int): Float = floor(t.coerceIn(0f, 0.999f) * (n - 1) + (bayer[(y and 3) * 4 + (x and 3)] + 0.5f) / 16f) / (n - 1)

    private val heavens = bitmap(w, shore) { b ->
        val mx = (0.3f * w).toInt()
        val my = 34
        for (y in 0 until shore) for (x in 0 until w) {
            val d = sqrt(((x - mx) * (x - mx) + (y - my) * (y - my)).toFloat())
            val low = (y / shore.toFloat()).let { it * it }
            var color = mix(sky, glow, step(low * 0.9f, 7, x, y))
            color = mix(color, moonlight, 0.16f * step((1f - d / 62f).coerceIn(0f, 1f), 5, x, y))
            if (d < 15f) {
                val pit = (x - mx + 5) * (x - mx + 5) + (y - my - 3) * (y - my - 3) < 14 || (x - mx - 6) * (x - mx - 6) + (y - my + 5) * (y - my + 5) < 8 || (x - mx - 3) * (x - mx - 3) + (y - my - 8) * (y - my - 8) < 6
                color = if (pit || d > 13.4f && x < mx) mix(moonlight, glow, 0.3f) else moonlight
            }
            b.setPixel(x, y, color)
        }
        for (i in 0 until 90) {
            val x = (pick(i) * w).toInt()
            val y = (pick(i + 200) * pick(i + 300) * 88).toInt()
            if ((x - mx) * (x - mx) + (y - my) * (y - my) > 700) b.setPixel(x, y, mix(sky, moonlight, 0.35f + 0.6f * pick(i + 400)))
        }
    }

    /** Heights that meet at the ends of the loop. */
    private fun ridge(x: Int, seed: Float, vararg waves: Pair<Int, Float>): Float {
        var y = 0f
        for ((n, a) in waves) y += a * sin(TURN * n * x / loop + seed * n)
        return y
    }

    private val mountains = bitmap(loop, 60) { b ->
        val body = mix(glow, c.velvet, 0.42f)
        for (x in 0 until loop) {
            // Peaks folded sharp, with snow on the side the moon lights.
            fun top(at: Int) = 30f - 15f * (1f - kotlin.math.abs(ridge(at, 1.3f, 3 to 0.7f, 5 to 0.5f))) - 7f * kotlin.math.abs(ridge(at, 0.7f, 11 to 0.8f)) - 3f * kotlin.math.abs(ridge(at, 2f, 29 to 1f))
            val t = top(x)
            val rising = top(x + 1) < t
            for (y in maxOf(t.toInt(), 0) until 60) {
                val deep = y - t
                // Snow lies above one height, its edge broken by the rock.
                val snow = y < 17 + (bayer[x * 5 and 15] - 8) / 4 && deep >= 0f
                b.setPixel(x, y, when {
                    snow -> mix(body, moonlight, if (rising) 0.18f else 0.42f)
                    y < 26 && rising -> mix(body, c.velvet, 0.26f)
                    else -> mix(body, c.velvet, 0.12f)
                })
            }
        }
    }
    private val hills = bitmap(loop, 40) { b ->
        val body = mix(glow, c.velvet, 0.72f)
        for (x in 0 until loop) {
            val t = 17f + ridge(x, 2.1f, 2 to 6f, 5 to 3.5f, 9 to 1.5f)
            for (y in t.toInt() until 40) b.setPixel(x, y, if (y - t < 1.2f) mix(body, moonlight, 0.12f) else body)
        }
        // A few farms with a light on.
        for (i in 0 until 9) {
            val x = (pick(i + 60) * loop).toInt()
            b.setPixel(x, 33 - (pick(i + 70) * 6).toInt(), lamp)
        }
    }
    private val pines = bitmap(loop, 34) { b ->
        val dark = mix(c.velvet, glow, 0.1f)
        for (x in 0 until loop) for (y in 29 until 34) b.setPixel(x, y, dark)
        for (i in 0 until 92) {
            val at = (i * loop / 92f + 4f * pick(i)).toInt()
            val tall = 9 + (17 * pick(i + 30) * (0.6f + 0.4f * sin(i * 0.35f))).toInt()
            for (y in 0 until tall) {
                val half = (y % 5) * 0.55f + y * 0.16f
                for (x in -half.toInt()..half.toInt()) b.setPixel(Math.floorMod(at + x, loop), 30 - tall + y, if (x < 0) mix(dark, moonlight, 0.07f) else dark)
            }
        }
    }
    private val arch = 40
    private val bridge = bitmap(arch, shore - deck + 6) { b ->
        val high = shore - deck + 6
        for (x in 0 until arch) for (y in 0 until high) {
            val dx = x - arch / 2 + 0.5f
            val dy = y - 25f
            val open = kotlin.math.abs(dx) < 15f && (dy > 0f || dx * dx + dy * dy < 225f)
            if (open) continue
            val joint = y > 7 && ((y - 7) % 4 == 0 || (x + if ((y - 7) / 4 % 2 == 0) 0 else 4) % 8 == 0)
            b.setPixel(x, y, when {
                y == 0 -> mix(stone, moonlight, 0.35f)
                y < 4 -> stone
                y == 4 || y == 5 -> stone.darker(0.4f)
                joint -> stone.darker(0.28f)
                else -> stone.darker(0.1f)
            })
        }
    }
    private val coach = bitmap(58, 20) { b ->
        val g = Canvas(b)
        fun box(x: Int, y: Int, x2: Int, y2: Int, color: Int) = g.drawRect(x.toFloat(), y.toFloat(), x2.toFloat(), y2.toFloat(), Paint().apply { this.color = color })
        box(2, 0, 56, 2, mix(coat, moonlight, 0.3f))
        box(1, 2, 57, 15, coat)
        box(1, 11, 57, 12, mix(coat, c.houselight, 0.5f))
        box(1, 13, 57, 15, coat.darker(0.35f))
        for (k in 0 until 7) {
            box(4 + 7 * k + if (k > 3) 1 else 0, 4, 9 + 7 * k + if (k > 3) 1 else 0, 9, lamp)
            box(4 + 7 * k + if (k > 3) 1 else 0, 4, 9 + 7 * k + if (k > 3) 1 else 0, 5, mix(lamp, Color.WHITE, 0.35f))
        }
        // Someone reading, someone asleep against the glass.
        box(13, 6, 15, 9, coat.darker(0.5f))
        box(34, 7, 37, 9, coat.darker(0.5f))
        box(35, 6, 36, 7, coat.darker(0.5f))
        box(0, 13, 1, 14, coat.darker(0.6f))
        box(57, 13, 58, 14, coat.darker(0.6f))
        for (x in intArrayOf(6, 12, 42, 48)) {
            box(x, 15, x + 5, 19, 0xFF000000.toInt().or(c.velvet.darker(0.5f)))
            box(x + 1, 16, x + 4, 18, stone)
        }
    }
    private val engine = bitmap(62, 27) { b ->
        val g = Canvas(b)
        val iron = mix(c.velvet.darker(0.35f), c.dust, 0.12f)
        fun box(x: Int, y: Int, x2: Int, y2: Int, color: Int) = g.drawRect(x.toFloat(), y.toFloat(), x2.toFloat(), y2.toFloat(), Paint().apply { this.color = color })
        // Tender, cab, boiler, dome, chimney.
        box(0, 10, 15, 21, iron)
        box(1, 8, 14, 10, iron.darker(0.4f))
        box(0, 18, 15, 19, coat)
        box(17, 3, 29, 21, iron)
        box(16, 2, 31, 4, mix(iron, moonlight, 0.25f))
        box(20, 6, 26, 11, lamp)
        box(29, 8, 56, 19, iron)
        box(29, 8, 56, 9, mix(iron, moonlight, 0.38f))
        box(29, 14, 56, 15, coat)
        box(36, 5, 41, 8, iron)
        box(37, 4, 40, 5, mix(c.houselight, iron, 0.4f))
        box(48, 2, 52, 8, iron)
        box(47, 1, 53, 3, mix(iron, moonlight, 0.2f))
        box(56, 9, 58, 18, mix(iron, moonlight, 0.14f))
        box(58, 11, 60, 14, moonlight)
        box(30, 19, 58, 21, iron.darker(0.3f))
        box(56, 21, 62, 25, coat)
        for (x in intArrayOf(2, 9)) wheel(g, x, 21, 5, iron)
        for (x in intArrayOf(23, 32, 41)) wheel(g, x, 18, 8, iron)
        wheel(g, 50, 21, 5, iron)
    }

    private fun wheel(g: Canvas, x: Int, y: Int, d: Int, iron: Int) {
        val p = Paint().apply { color = mix(iron, c.ember, 0.45f) }
        g.drawRect(x + 1f, y.toFloat(), x + d - 1f, (y + d).toFloat(), p)
        g.drawRect(x.toFloat(), y + 1f, (x + d).toFloat(), y + d - 1f, p)
        p.color = iron.darker(0.5f)
        g.drawRect(x + 2f, y + 2f, x + d - 2f, y + d - 2f, p)
    }

    private fun strip(canvas: Canvas, b: Bitmap, y: Int, moved: Int, p: Paint = paint) {
        var x = -Math.floorMod(moved, b.width)
        while (x < w) {
            canvas.drawBitmap(b, x.toFloat(), y.toFloat(), p)
            x += b.width
        }
    }

    private fun box(canvas: Canvas, x: Int, y: Int, across: Int, down: Int, color: Int) {
        paint.color = color
        canvas.drawRect(x.toFloat(), y.toFloat(), (x + across).toFloat(), (y + down).toFloat(), paint)
        paint.color = Color.BLACK
    }

    override fun draw(canvas: Canvas, time: Float) {
        val pixel = height / h.toFloat()
        canvas.scale(pixel, pixel)
        // Whole pixels only, and one for each frame at the front.
        val moved = (time * 30f).toInt()
        land(canvas, moved, time, paint)
        lake(canvas, moved, time)
    }

    private fun land(canvas: Canvas, moved: Int, time: Float, p: Paint) {
        canvas.drawBitmap(heavens, 0f, 0f, p)
        strip(canvas, mountains, shore - 60, moved / 24, p)
        strip(canvas, hills, shore - 38, moved / 8, p)
        strip(canvas, pines, shore - 33, moved / 3, p)
        strip(canvas, bridge, deck, moved, p)
        train(canvas, moved, time, p)
    }

    private fun train(canvas: Canvas, moved: Int, time: Float, p: Paint) {
        val front = (0.76f * w).toInt() + (6 * sin(time * 0.11f)).toInt()
        // Steam rolls back over the coaches, growing and thinning.
        if (p === paint) for (i in 0 until 26) {
            val age = (moved / 2 + i * 3) % 78
            val n = (moved / 2 + i * 3) / 78 * 31 + i
            val size = 2 + age / 9
            val x = front - 13 - (age * 1.9f).toInt()
            val y = deck - 27 - (age * 0.28f).toInt() - (3 * pick(n)).toInt() - size / 2
            val tone = mix(mix(sky, glow, 0.5f), moonlight, 0.42f * (1f - age / 78f)).alpha(0.85f * (1f - age / 78f))
            box(canvas, x + 1, y, size, size + 2, tone)
            box(canvas, x, y + 1, size + 2, size, tone)
        }
        canvas.drawBitmap(engine, front - 62f, deck - 26f, p)
        for (k in 0 until 6) {
            // One coach at a time rides over the joint in the rails.
            val jolt = if ((moved + k * 9) % 70 < 3) 1 else 0
            canvas.drawBitmap(coach, front - 62f - 59f * (k + 1), deck - 19f - jolt, p)
        }
    }

    private val dim = mix(c.velvet, c.horizon, 0.5f)

    private fun lake(canvas: Canvas, moved: Int, time: Float) {
        canvas.save()
        canvas.clipRect(0, shore, w, h)
        canvas.drawColor(dim)
        canvas.save()
        canvas.translate(0f, 2f * shore)
        canvas.scale(1f, -1f)
        land(canvas, moved, time, faded)
        canvas.restore()
        // Ripples cut the reflection into dashes that drift.
        for (y in shore + 1 until h) {
            val deep = y - shore
            if (y % 2 == 0 && deep > 3) continue
            for (i in 0 until 7) {
                val n = y * 13 + i
                val long = 5 + (pick(n) * (8 + deep)).toInt()
                val x = Math.floorMod((pick(n + 500) * w * 1.3f).toInt() - moved * (deep + 12) / 34, w + 60) - 50
                val lit = pick(n + 900) > 0.86f && sin(time * 1.4f + n) > 0f
                box(canvas, x, y, if (lit) long / 2 else long, 1, if (lit) mix(dim, moonlight, 0.34f) else dim.alpha(0.6f))
            }
        }
        box(canvas, 0, shore, w, 1, mix(dim, moonlight, 0.16f))
        canvas.restore()
    }
}
