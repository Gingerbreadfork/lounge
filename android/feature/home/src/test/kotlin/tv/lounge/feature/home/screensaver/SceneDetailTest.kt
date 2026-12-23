package tv.lounge.feature.home.screensaver

import java.nio.IntBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Where a scene's detail is drawn, and how much of it. */
class SceneDetailTest {
    private val white = 0xFFFFFFFF.toInt()
    private val black = 0xFF000000.toInt()

    /** A picture of 30 by 30, ten tiles each way, in rows of 32. */
    private fun picture(at: (Int, Int) -> Int): IntBuffer = IntBuffer.wrap(IntArray(32 * 30) { i -> if (i % 32 < 30) at(i % 32, i / 32) else white })

    private fun DetailTiles.boxes(): Set<List<Float>> = (0 until used step 12).map { i -> listOf(corners[i], corners[i + 1], corners[i + 8], corners[i + 9]) }.toSet()

    @Test
    fun aFlatPictureAndAnEvenSlopeNeedNoDetail() {
        val tiles = DetailTiles(30, 30)
        tiles.find(picture { _, _ -> black }, 32, 3f, 3f, share = 1f)
        assertEquals(0, tiles.used)
        val slope = DetailTiles(30, 30)
        slope.find(picture { x, _ -> black or (x * 8) or (x * 8 shl 8) or (x * 8 shl 16) }, 32, 3f, 3f, share = 1f)
        assertEquals(0, slope.used)
    }

    @Test
    fun aPointGetsItsTileAndAnEdgeARunAlongIt() {
        val point = DetailTiles(30, 30)
        point.find(picture { x, y -> if (x == 13 && y == 16) white else black }, 32, 3f, 3f, share = 1f)
        assertEquals(setOf(listOf(36f, 45f, 45f, 54f)), point.boxes())
        // The step falls between the fourth row of tiles and the fifth, and shows on both sides.
        val edge = DetailTiles(30, 30)
        edge.find(picture { _, y -> if (y < 12) black else white }, 32, 3f, 3f, share = 1f)
        assertEquals(setOf(listOf(0f, 27f, 90f, 36f), listOf(0f, 36f, 90f, 45f)), edge.boxes())
        assertTrue((0 until edge.used / 2).all { edge.cover[it] == white })
    }

    @Test
    fun aShareTooSmallForAllDrawsTheWorst() {
        val tiles = DetailTiles(30, 30)
        val two = picture { x, y ->
            when {
                x == 4 && y == 4 -> white
                x == 22 && y == 22 -> 0xFF404040.toInt()
                else -> black
            }
        }
        tiles.find(two, 32, 3f, 3f, share = 0.01f)
        assertEquals(setOf(listOf(9f, 9f, 18f, 18f)), tiles.boxes())
        repeat(2) { tiles.find(two, 32, 3f, 3f, share = 0.02f) }
        assertEquals(2, tiles.boxes().size)
    }

    @Test
    fun eachHalfIsSearchedInTurnAfterTheFirstTime() {
        val tiles = DetailTiles(30, 30)
        tiles.find(picture { _, _ -> black }, 32, 3f, 3f, share = 1f)
        val points = picture { x, y -> if (x == 13 && (y == 4 || y == 25)) white else black }
        tiles.find(points, 32, 3f, 3f, share = 1f)
        assertEquals(1, tiles.boxes().size)
        tiles.find(points, 32, 3f, 3f, share = 1f)
        assertEquals(2, tiles.boxes().size)
    }

    @Test
    fun scoresAreTakenFromTheWorstDown() {
        val counts = IntArray(256)
        counts[200] = 5
        counts[50] = 10
        counts[WORTH_DRAWING - 1] = 1_000
        assertEquals(WORTH_DRAWING, scoreToDraw(counts, 15))
        assertEquals(51, scoreToDraw(counts, 14))
        assertEquals(201, scoreToDraw(counts, 4))
    }

    @Test
    fun theShareClimbsQuicklyUntilItMeetsTheBudgetAndThenMovesGently() {
        val s = DetailShare()
        val start = s.share
        repeat(10) { s.frame(10f, 24f) }
        assertEquals(start * 1.3f, s.share, 1e-4f)
        repeat(10) { s.frame(30f, 24f) }
        val met = s.share
        assertTrue(met < start * 1.3f)
        repeat(44) { s.frame(10f, 24f) }
        assertEquals(met, s.share, 0f)
        s.frame(10f, 24f)
        assertEquals(met * 1.07f, s.share, 1e-4f)
        // It stays put near the budget and never leaves its bounds.
        repeat(450) { s.frame(19.5f, 24f) }
        assertEquals(met * 1.07f, s.share, 1e-4f)
        repeat(4_500) { s.frame(60f, 24f) }
        assertEquals(0.01f, s.share, 1e-4f)
        repeat(9_000) { s.frame(1f, 24f) }
        assertEquals(0.4f, s.share, 1e-4f)
    }
}
