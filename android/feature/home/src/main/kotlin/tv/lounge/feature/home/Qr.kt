package tv.lounge.feature.home

/**
 * A QR code made without the core, for a screen that shows when the core will not open. Bytes
 * only, at the lowest level of error correction, which holds the most and suits a clean screen.
 */
internal class Qr private constructor(val size: Int, private val dark: BooleanArray) {
    /** Whether the module at [x], [y] is dark. */
    operator fun get(x: Int, y: Int): Boolean = dark[y * size + x]

    companion object {
        /** The most bytes a code can hold. */
        const val MOST_BYTES = 2953

        /** The smallest code that holds [data], or null when none can. [mask] fixes the pattern, for tests. */
        fun of(data: ByteArray, mask: Int? = null, atLeast: Int = 1): Qr? {
            val version = (atLeast..40).firstOrNull { data.size <= roomFor(it) } ?: return null
            val size = version * 4 + 17
            val grid = Grid(size)
            grid.drawFunctionPatterns(version)
            grid.drawCodewords(withCorrection(codewords(data, version), version))
            val chosen = mask ?: (0..7).minBy { candidate ->
                grid.applyMask(candidate)
                grid.drawFormat(candidate)
                grid.penalty().also { grid.applyMask(candidate) }
            }
            grid.applyMask(chosen)
            grid.drawFormat(chosen)
            return Qr(size, grid.dark)
        }

        /** How many bytes of data a code of [version] holds. */
        internal fun roomFor(version: Int): Int = dataCodewords(version) - if (version < 10) 2 else 3

        private val correctionPerBlock = intArrayOf(
            0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28,
            28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
        )
        private val blocks = intArrayOf(
            0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8,
            8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25,
        )

        /** The bits a code of [version] has for data and error correction together. */
        private fun rawModules(version: Int): Int {
            var modules = (16 * version + 128) * version + 64
            if (version >= 2) {
                val aligned = version / 7 + 2
                modules -= (25 * aligned - 10) * aligned - 55
                if (version >= 7) modules -= 36
            }
            return modules
        }

        private fun dataCodewords(version: Int): Int = rawModules(version) / 8 - correctionPerBlock[version] * blocks[version]

        /** [data] as the code's data codewords: the mode, the length, the bytes, then padding. */
        internal fun codewords(data: ByteArray, version: Int): ByteArray {
            val room = dataCodewords(version)
            val bits = BitWriter(room)
            bits.put(0b0100, 4)
            bits.put(data.size, if (version < 10) 8 else 16)
            for (b in data) bits.put(b.toInt() and 0xFF, 8)
            bits.put(0, minOf(4, room * 8 - bits.length))
            bits.put(0, (8 - bits.length % 8) % 8)
            var pad = 0xEC
            while (bits.length < room * 8) {
                bits.put(pad, 8)
                pad = pad xor 0xEC xor 0x11
            }
            return bits.bytes
        }

        /** [data] split into blocks, each followed by its correction, and dealt out a byte from each in turn. */
        private fun withCorrection(data: ByteArray, version: Int): ByteArray {
            val count = blocks[version]
            val correction = correctionPerBlock[version]
            val raw = rawModules(version) / 8
            val short = count - raw % count
            val shortLength = raw / count
            val divisor = divisorFor(correction)
            val dealt = ArrayList<ByteArray>(count)
            var at = 0
            for (i in 0 until count) {
                val length = shortLength - correction + if (i < short) 0 else 1
                val block = data.copyOfRange(at, at + length)
                at += length
                val whole = ByteArray(shortLength + 1)
                block.copyInto(whole)
                // A short block leaves the place of a long one's last data byte empty.
                remainder(block, divisor).copyInto(whole, whole.size - correction)
                dealt += whole
            }
            val out = ByteArray(raw)
            var to = 0
            for (i in 0..shortLength) {
                for ((j, block) in dealt.withIndex()) {
                    if (i != shortLength - correction || j >= short) out[to++] = block[i]
                }
            }
            return out
        }

        /** The Reed-Solomon divisor of [degree], highest power left out. */
        private fun divisorFor(degree: Int): ByteArray {
            val divisor = ByteArray(degree)
            divisor[degree - 1] = 1
            var root = 1
            repeat(degree) {
                for (j in divisor.indices) {
                    divisor[j] = times(divisor[j].toInt() and 0xFF, root).toByte()
                    if (j + 1 < divisor.size) divisor[j] = (divisor[j].toInt() xor divisor[j + 1].toInt()).toByte()
                }
                root = times(root, 0x02)
            }
            return divisor
        }

        private fun remainder(data: ByteArray, divisor: ByteArray): ByteArray {
            val left = ByteArray(divisor.size)
            for (b in data) {
                val factor = (b.toInt() xor left[0].toInt()) and 0xFF
                left.copyInto(left, 0, 1)
                left[left.size - 1] = 0
                for (i in left.indices) left[i] = (left[i].toInt() xor times(divisor[i].toInt() and 0xFF, factor)).toByte()
            }
            return left
        }

        /** The product of two bytes in the field the code's correction is worked in. */
        private fun times(x: Int, y: Int): Int {
            var product = 0
            for (i in 7 downTo 0) {
                product = (product shl 1) xor ((product ushr 7) * 0x11D)
                product = product xor (((y ushr i) and 1) * x)
            }
            return product
        }
    }

    private class BitWriter(room: Int) {
        val bytes = ByteArray(room)
        var length = 0

        fun put(value: Int, count: Int) {
            for (i in count - 1 downTo 0) {
                if ((value ushr i) and 1 != 0) bytes[length ushr 3] = (bytes[length ushr 3].toInt() or (0x80 ushr (length and 7))).toByte()
                length++
            }
        }
    }

    /** The modules as they are drawn, with the ones that are part of the pattern marked so data goes round them. */
    private class Grid(val size: Int) {
        val dark = BooleanArray(size * size)
        private val fixed = BooleanArray(size * size)

        private fun set(x: Int, y: Int, on: Boolean) {
            dark[y * size + x] = on
            fixed[y * size + x] = true
        }

        fun drawFunctionPatterns(version: Int) {
            for (i in 0 until size) {
                set(6, i, i % 2 == 0)
                set(i, 6, i % 2 == 0)
            }
            drawFinder(3, 3)
            drawFinder(size - 4, 3)
            drawFinder(3, size - 4)
            val places = alignmentPlaces(version)
            for ((i, x) in places.withIndex()) {
                for ((j, y) in places.withIndex()) {
                    // Three corners hold the finders.
                    val corner = (i == 0 && j == 0) || (i == 0 && j == places.lastIndex) || (i == places.lastIndex && j == 0)
                    if (!corner) drawAlignment(x, y)
                }
            }
            drawFormat(0)
            drawVersion(version)
        }

        private fun drawFinder(cx: Int, cy: Int) {
            for (dy in -4..4) {
                for (dx in -4..4) {
                    val x = cx + dx
                    val y = cy + dy
                    if (x in 0 until size && y in 0 until size) {
                        val ring = maxOf(kotlin.math.abs(dx), kotlin.math.abs(dy))
                        set(x, y, ring != 2 && ring != 4)
                    }
                }
            }
        }

        private fun drawAlignment(cx: Int, cy: Int) {
            for (dy in -2..2) for (dx in -2..2) set(cx + dx, cy + dy, maxOf(kotlin.math.abs(dx), kotlin.math.abs(dy)) != 1)
        }

        private fun alignmentPlaces(version: Int): IntArray {
            if (version == 1) return IntArray(0)
            val count = version / 7 + 2
            val step = if (version == 32) 26 else (version * 4 + count * 2 + 1) / (count * 2 - 2) * 2
            val places = IntArray(count)
            places[0] = 6
            var at = size - 7
            for (i in count - 1 downTo 1) {
                places[i] = at
                at -= step
            }
            return places
        }

        /** Writes which mask is in use, twice, with its own error correction. */
        fun drawFormat(mask: Int) {
            // The two bits before the mask say the level of correction, which is the lowest.
            val data = (1 shl 3) or mask
            var rem = data
            repeat(10) { rem = (rem shl 1) xor ((rem ushr 9) * 0x537) }
            val bits = ((data shl 10) or rem) xor 0x5412
            fun bit(i: Int) = (bits ushr i) and 1 != 0
            for (i in 0..5) set(8, i, bit(i))
            set(8, 7, bit(6))
            set(8, 8, bit(7))
            set(7, 8, bit(8))
            for (i in 9..14) set(14 - i, 8, bit(i))
            for (i in 0..7) set(size - 1 - i, 8, bit(i))
            for (i in 8..14) set(8, size - 15 + i, bit(i))
            set(8, size - 8, true)
        }

        private fun drawVersion(version: Int) {
            if (version < 7) return
            var rem = version
            repeat(12) { rem = (rem shl 1) xor ((rem ushr 11) * 0x1F25) }
            val bits = (version shl 12) or rem
            for (i in 0..17) {
                val on = (bits ushr i) and 1 != 0
                val a = size - 11 + i % 3
                val b = i / 3
                set(a, b, on)
                set(b, a, on)
            }
        }

        /** Lays [codewords] out in the zigzag the code is read in, two columns at a time from the right. */
        fun drawCodewords(codewords: ByteArray) {
            var i = 0
            var right = size - 1
            while (right >= 1) {
                if (right == 6) right = 5
                for (step in 0 until size) {
                    for (j in 0..1) {
                        val x = right - j
                        val upward = ((right + 1) and 2) == 0
                        val y = if (upward) size - 1 - step else step
                        if (!fixed[y * size + x] && i < codewords.size * 8) {
                            dark[y * size + x] = (codewords[i ushr 3].toInt() ushr (7 - (i and 7))) and 1 != 0
                            i++
                        }
                    }
                }
                right -= 2
            }
        }

        /** Flips the data modules that [mask] picks. Doing it twice puts them back. */
        fun applyMask(mask: Int) {
            for (y in 0 until size) {
                for (x in 0 until size) {
                    val flip = when (mask) {
                        0 -> (x + y) % 2 == 0
                        1 -> y % 2 == 0
                        2 -> x % 3 == 0
                        3 -> (x + y) % 3 == 0
                        4 -> (x / 3 + y / 2) % 2 == 0
                        5 -> x * y % 2 + x * y % 3 == 0
                        6 -> (x * y % 2 + x * y % 3) % 2 == 0
                        else -> ((x + y) % 2 + x * y % 3) % 2 == 0
                    }
                    if (flip && !fixed[y * size + x]) dark[y * size + x] = !dark[y * size + x]
                }
            }
        }

        /** How hard the code is to read as it stands, by the standard's four counts. Lower is better. */
        fun penalty(): Int {
            var result = 0
            for (across in listOf(true, false)) {
                for (a in 0 until size) {
                    var colour = false
                    var run = 0
                    val history = IntArray(7)
                    for (b in 0 until size) {
                        val here = if (across) dark[a * size + b] else dark[b * size + a]
                        if (here == colour) {
                            run++
                            if (run == 5) result += 3 else if (run > 5) result++
                        } else {
                            addRun(run, history)
                            if (!colour) result += finderLike(history) * 40
                            colour = here
                            run = 1
                        }
                    }
                    result += endOfLine(colour, run, history) * 40
                }
            }
            for (y in 0 until size - 1) {
                for (x in 0 until size - 1) {
                    val c = dark[y * size + x]
                    if (c == dark[y * size + x + 1] && c == dark[(y + 1) * size + x] && c == dark[(y + 1) * size + x + 1]) result += 3
                }
            }
            val total = size * size
            val darks = dark.count { it }
            val off = (kotlin.math.abs(darks * 20 - total * 10) + total - 1) / total - 1
            return result + off * 10
        }

        private fun addRun(run: Int, history: IntArray) {
            // The edge of the code counts as a light run as wide as the code.
            val length = if (history[0] == 0) run + size else run
            history.copyInto(history, 1, 0, history.size - 1)
            history[0] = length
        }

        /** How many finder-like runs, dark light dark-three-wide light dark with light on a side, end here. */
        private fun finderLike(history: IntArray): Int {
            val n = history[1]
            val core = n > 0 && history[2] == n && history[3] == n * 3 && history[4] == n && history[5] == n
            return (if (core && history[0] >= n * 4 && history[6] >= n) 1 else 0) + (if (core && history[6] >= n * 4 && history[0] >= n) 1 else 0)
        }

        private fun endOfLine(colour: Boolean, run: Int, history: IntArray): Int {
            var last = run
            if (colour) {
                addRun(last, history)
                last = 0
            }
            addRun(last + size, history)
            return finderLike(history)
        }
    }
}
