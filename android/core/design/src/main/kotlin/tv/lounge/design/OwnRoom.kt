package tv.lounge.design

import androidx.compose.ui.graphics.Color
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

/**
 * A room of the person's own (DESIGN.md §3.1): the colour of its walls and of its lamp. Every
 * colour of the theme follows from these choices, and clears the bar the built-in rooms clear.
 * The walls and the lamp are each one of the colours named here or any colour the person picks.
 */
data class OwnRoom(
    val walls: Walls = Walls.Blue,
    val strength: Strength = Strength.Rich,
    val depth: Depth = Depth.Dim,
    val lamp: Lamp = Lamp.Orange,
    val glow: Glow = Glow.Bright,
    /** The hue of picked walls in degrees, and how much colour they have, of a hundred. */
    val wallHue: Int = 240,
    val wallColour: Int = 80,
    /** The hue of a picked lamp in degrees, and how much colour it has, of a hundred. */
    val lampHue: Int = 22,
    val lampColour: Int = 100,
) {
    /** The colour of the walls, as a hue in degrees. Grey has none, and Picked takes the room's own. */
    enum class Walls(val hue: Float?) {
        Red(0f), Orange(22f), Yellow(58f), Lime(80f), Green(125f), Mint(156f), Cyan(188f), Azure(214f), Blue(240f), Violet(266f), Magenta(292f), Pink(330f), Grey(null), Picked(null),
    }

    /** How much colour the walls have. */
    enum class Strength(val saturation: Float) { Faint(0.20f), Soft(0.34f), Rich(0.50f) }

    /** How dark the room is, as the contrast the white text has on its walls. Black is true black. */
    enum class Depth(val contrast: Float?) { Dim(16.0f), Dark(17.6f), Black(null) }

    /**
     * The colour of the lamp. Red and green are left out of the named ones: they are the colours of
     * a warning and of a success. Picked takes the room's own hue and colour.
     */
    enum class Lamp(val hue: Float, val saturation: Float) {
        Orange(22f, 1f), Amber(38f, 0.95f), Yellow(52f, 0.95f), Lime(72f, 0.75f), Cyan(186f, 0.78f), Azure(208f, 0.85f), Blue(230f, 1f), Violet(256f, 1f), Magenta(300f, 1f), Pink(329f, 1f), White(33f, 0.30f), Picked(0f, 0f),
    }

    /** How strong the lamp's colour is. */
    enum class Glow { Soft, Bright }

    /** Whether the person has picked a colour for the walls, or for the lamp, in use now or not. */
    private val wallsPicked: Boolean get() = wallHue != PLAIN.wallHue || wallColour != PLAIN.wallColour
    private val lampPicked: Boolean get() = lampHue != PLAIN.lampHue || lampColour != PLAIN.lampColour

    /**
     * The choices as one word, for the settings and a backup to carry. The picked colours follow
     * once there are any, so one that is out of use is there to come back to.
     */
    val spec: String
        get() = "$walls.$strength.$depth.$lamp.$glow" +
            if (walls == Walls.Picked || lamp == Lamp.Picked || wallsPicked || lampPicked) ".$wallHue.$wallColour.$lampHue.$lampColour" else ""

    /** The hue of the walls in degrees, and how much colour they have, from none to one. */
    private val wallsHue: Float get() = if (walls == Walls.Picked) wallHue.toFloat() else walls.hue ?: 0f
    private val wallsSaturation: Float
        get() = when (walls) {
            Walls.Picked -> wallColour / 100f * MOST_WALL_COLOUR
            Walls.Grey -> 0f
            else -> strength.saturation
        }

    /** The hue of the lamp in degrees, and how much colour it has, from none to one. */
    private val lampsHue: Float get() = if (lamp == Lamp.Picked) lampHue.toFloat() else lamp.hue
    private val lampsSaturation: Float
        get() = when {
            lamp == Lamp.Picked -> lampColour / 100f
            lamp == Lamp.White -> if (glow == Glow.Bright) lamp.saturation else lamp.saturation / 2
            glow == Glow.Bright -> lamp.saturation
            else -> lamp.saturation * SOFT_GLOW
        }

    /**
     * This room with walls of any colour: the colour picked for them before, or else the colour
     * they are now. Grey walls start with some colour, so that the hue can be seen.
     */
    fun pickingWalls(): OwnRoom = when {
        wallsPicked || wallsSaturation == 0f -> copy(walls = Walls.Picked)
        else -> copy(walls = Walls.Picked, wallHue = wallsHue.roundToInt().mod(360), wallColour = (wallsSaturation / MOST_WALL_COLOUR * 100f).roundToInt().coerceIn(0, 100))
    }

    /** This room with a lamp of any colour, chosen as [pickingWalls] chooses the walls'. A lamp near white starts with some colour. */
    fun pickingLamp(): OwnRoom = when {
        lampPicked -> copy(lamp = Lamp.Picked)
        lampsSaturation < FAINT -> copy(lamp = Lamp.Picked, lampHue = lampsHue.roundToInt().mod(360), lampColour = SOME_LAMP_COLOUR)
        else -> copy(lamp = Lamp.Picked, lampHue = lampsHue.roundToInt().mod(360), lampColour = (lampsSaturation * 100f).roundToInt().coerceIn(0, 100))
    }

    /** The walls' and the lamp's colour as a picker shows them: bright enough to tell apart, where the wall itself is near black. */
    val wallSample: Color get() = sample(wallsHue, wallsSaturation / MOST_WALL_COLOUR)
    val lampSample: Color get() = sample(lampsHue, lampsSaturation)

    /** The theme these choices make. */
    fun colors(): LoungeColors = made.getOrPut(this, ::make)

    private fun make(): LoungeColors {
        val hue = wallsHue
        val saturation = wallsSaturation
        val black = depth.contrast == null
        val velvet = depth.contrast?.let { wall(hue, saturation, it) } ?: 0x000000
        val lampAt = lampsHue
        val lampSaturation = lampsSaturation
        val glowContrast = if (glow == Glow.Bright) BRIGHT_LAMP else SOFT_LAMP
        val lampContrast = when (lamp) {
            Lamp.White -> WHITE_LAMP
            // A picked lamp with little colour is a white one, and is lit as one.
            Lamp.Picked -> WHITE_LAMP + (glowContrast - WHITE_LAMP) * (lampSaturation / 0.5f).coerceAtMost(1f)
            else -> glowContrast
        }
        // A state never reads as the lamp: its red and its green lean away from a lamp near them.
        // A lamp with almost no colour is near neither.
        val coloured = lampSaturation >= FAINT
        val ember = when {
            !coloured -> 356f
            lampAt < 6f || lampAt >= 345f -> (lampAt + 26f) % 360f
            lampAt < 14f -> 345f
            lampAt <= 30f -> 350f
            lampAt >= 285f -> 6f
            else -> 356f
        }
        val signal = when {
            !coloured -> 150f
            lampAt in 45f..110f -> 166f
            lampAt in 110f..140f -> 172f
            lampAt in 140f..165f -> 100f
            lampAt in 165f..205f -> 95f
            else -> 150f
        }
        return LoungeColors(
            velvet = opaque(velvet),
            curtain = opaque(lit(hue, saturation * 0.87f, if (black) 1.20f else 1.15f, velvet)),
            curtainEdge = opaque(lit(hue, saturation * 0.75f, if (black) 1.62f else 1.45f, velvet)),
            limelight = LoungeColors.Dusk.limelight,
            dust = opaque(lit(hue, max(saturation * 0.45f, 0.03f), 7.8f, velvet)),
            houselight = opaque(lit(lampAt, lampSaturation, lampContrast, velvet)),
            ember = opaque(lit(ember, 1f, 6.2f, velvet)),
            signal = opaque(lit(signal, 0.62f, 11.8f, velvet)),
            scrim = Color(0x66000000L or velvet.toLong()),
            spillScale = if (black) 0.5f else 1f,
            horizon = opaque(if (black) velvet else lit(hue + 8f, saturation, 1.05f, velvet)),
        )
    }

    companion object {
        private const val SOFT_GLOW = 0.62f
        private const val SOFT_LAMP = 12.6f
        private const val BRIGHT_LAMP = 9.6f
        private const val WHITE_LAMP = 14.0f

        /** How much colour the most coloured picked walls have, from none to one. */
        private const val MOST_WALL_COLOUR = 0.6f

        /** Under this much colour, from none to one, a hue can hardly be told. */
        private const val FAINT = 0.35f

        /** The colour, of a hundred, a lamp with almost none starts with once it is any colour. */
        private const val SOME_LAMP_COLOUR = 70

        /** A picked colour lighter than this is a pale one, and is measured by the colour it shows. */
        private const val PALE = 0.8f

        /** A room nothing has been picked for. */
        private val PLAIN = OwnRoom()

        /** The themes worked out last, so a room in use is worked out once. */
        private val made = java.util.Collections.synchronizedMap(
            object : LinkedHashMap<OwnRoom, LoungeColors>(32, 0.75f, true) {
                override fun removeEldestEntry(eldest: MutableMap.MutableEntry<OwnRoom, LoungeColors>): Boolean = size > 32
            },
        )

        /** The colour of this hue, with [colour] of it from none to one, as a picker shows it. */
        fun sample(hue: Float, colour: Float): Color = opaque(hsl(hue, colour.coerceIn(0f, 1f), 0.58f))

        /**
         * The hue in degrees and the colour, of a hundred, of a colour picked as 0xRRGGBB. A pale
         * tint of white counts as having little colour, though it holds all that so light a colour can.
         */
        fun picked(rgb: Int): Pair<Int, Int> {
            val (hue, _) = hueAndSaturation(rgb and 0xFFFFFF)
            val channels = listOf(rgb shr 16 and 0xFF, rgb shr 8 and 0xFF, rgb and 0xFF).map { it / 255f }
            val spread = channels.max() - channels.min()
            val lightness = ((channels.max() + channels.min()) / 2f).coerceAtMost(PALE)
            val colour = if (spread == 0f) 0f else spread / (1f - abs(2f * lightness - 1f))
            return hue.roundToInt().mod(360) to (colour * 100f).roundToInt().coerceIn(0, 100)
        }

        /** The room [spec] names, or null when it is not one. */
        fun parse(spec: String): OwnRoom? {
            val parts = spec.split('.')
            if (parts.size != 5 && parts.size != 9) return null
            val numbers = parts.drop(5).map { it.toIntOrNull() ?: return null }
            val plain = PLAIN
            return OwnRoom(
                wallHue = numbers.getOrNull(0)?.mod(360) ?: plain.wallHue,
                wallColour = numbers.getOrNull(1)?.coerceIn(0, 100) ?: plain.wallColour,
                lampHue = numbers.getOrNull(2)?.mod(360) ?: plain.lampHue,
                lampColour = numbers.getOrNull(3)?.coerceIn(0, 100) ?: plain.lampColour,
                walls = Walls.entries.firstOrNull { it.name == parts[0] } ?: return null,
                strength = Strength.entries.firstOrNull { it.name == parts[1] } ?: return null,
                depth = Depth.entries.firstOrNull { it.name == parts[2] } ?: return null,
                lamp = Lamp.entries.firstOrNull { it.name == parts[3] } ?: return null,
                glow = Glow.entries.firstOrNull { it.name == parts[4] } ?: return null,
            )
        }

        /** The room closest to [colors], for a theme that starts from the one in use. */
        fun nearest(colors: LoungeColors): OwnRoom {
            val velvet = rgb(colors.velvet)
            val lamp = rgb(colors.houselight)
            // A black wall has no colour of its own, so the panels over it say what the room's is.
            val (hue, saturation) = hueAndSaturation(if (velvet == 0) rgb(colors.curtain) else velvet)
            val (lampHue, lampSaturation) = hueAndSaturation(lamp)
            val white = ratio(rgb(colors.limelight), velvet)
            val lampChoice = if (lampSaturation < 0.45f) Lamp.White else Lamp.entries.filter { it != Lamp.White && it != Lamp.Picked }.minBy { around(it.hue, lampHue) }
            return OwnRoom(
                walls = if (saturation < 0.06f) Walls.Grey else Walls.entries.filter { it.hue != null }.minBy { around(it.hue!!, hue) },
                strength = Strength.entries.minBy { abs(it.saturation - saturation) },
                depth = when {
                    velvet == 0 -> Depth.Black
                    white >= (Depth.Dim.contrast!! + Depth.Dark.contrast!!) / 2 -> Depth.Dark
                    else -> Depth.Dim
                },
                lamp = lampChoice,
                glow = if (lampSaturation >= lampChoice.saturation * (1 + SOFT_GLOW) / 2) Glow.Bright else Glow.Soft,
            )
        }
    }
}

private const val LIMELIGHT = 0xF6EFE7

private fun opaque(rgb: Int): Color = Color(0xFF000000L or rgb.toLong())

private fun rgb(color: Color): Int = color.toArgbInt() and 0xFFFFFF

/** How far apart two hues are, in degrees round the wheel. */
private fun around(a: Float, b: Float): Float = abs((a - b + 540f) % 360f - 180f)

/** The colour of this hue, saturation and lightness, as 0xRRGGBB. */
private fun hsl(hue: Float, saturation: Float, lightness: Float): Int {
    val h = ((hue % 360f) + 360f) % 360f / 60f
    val chroma = (1f - abs(2f * lightness - 1f)) * saturation
    val x = chroma * (1f - abs(h % 2f - 1f))
    val (r, g, b) = when (h.toInt()) {
        0 -> Triple(chroma, x, 0f)
        1 -> Triple(x, chroma, 0f)
        2 -> Triple(0f, chroma, x)
        3 -> Triple(0f, x, chroma)
        4 -> Triple(x, 0f, chroma)
        else -> Triple(chroma, 0f, x)
    }
    val m = lightness - chroma / 2f
    fun channel(v: Float) = ((v + m) * 255f).roundToInt().coerceIn(0, 255)
    return (channel(r) shl 16) or (channel(g) shl 8) or channel(b)
}

private fun hueAndSaturation(rgb: Int): Pair<Float, Float> {
    val r = (rgb shr 16 and 0xFF) / 255f
    val g = (rgb shr 8 and 0xFF) / 255f
    val b = (rgb and 0xFF) / 255f
    val hi = max(r, max(g, b))
    val lo = min(r, min(g, b))
    val spread = hi - lo
    if (spread == 0f) return 0f to 0f
    val lightness = (hi + lo) / 2f
    val saturation = spread / (1f - abs(2f * lightness - 1f))
    val hue = when (hi) {
        r -> ((g - b) / spread + 6f) % 6f
        g -> (b - r) / spread + 2f
        else -> (r - g) / spread + 4f
    }
    return hue * 60f to saturation
}

/** WCAG relative luminance of 0xRRGGBB. */
private fun luminance(rgb: Int): Double {
    fun linear(channel: Int): Double {
        val v = channel / 255.0
        return if (v <= 0.03928) v / 12.92 else ((v + 0.055) / 1.055).pow(2.4)
    }
    return 0.2126 * linear(rgb shr 16 and 0xFF) + 0.7152 * linear(rgb shr 8 and 0xFF) + 0.0722 * linear(rgb and 0xFF)
}

private fun ratio(a: Int, b: Int): Double {
    val la = luminance(a)
    val lb = luminance(b)
    return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)
}

/** The wall of this hue and saturation that leaves the white text at [contrast] to one. */
private fun wall(hue: Float, saturation: Float, contrast: Float): Int {
    var lo = 0f
    var hi = 0.5f
    repeat(24) {
        val mid = (lo + hi) / 2f
        if (ratio(LIMELIGHT, hsl(hue, saturation, mid)) > contrast) lo = mid else hi = mid
    }
    return hsl(hue, saturation, lo)
}

/** The colour of this hue and saturation that stands at [contrast] to one, lighter, against [on]. */
private fun lit(hue: Float, saturation: Float, contrast: Float, on: Int): Int {
    val ground = luminance(on)
    var lo = 0f
    var hi = 1f
    repeat(24) {
        val mid = (lo + hi) / 2f
        val colour = hsl(hue, saturation, mid)
        if (luminance(colour) < ground || ratio(colour, on) < contrast) lo = mid else hi = mid
    }
    return hsl(hue, saturation, hi)
}
