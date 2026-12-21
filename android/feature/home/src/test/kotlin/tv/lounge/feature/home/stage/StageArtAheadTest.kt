package tv.lounge.feature.home.stage

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import tv.lounge.core.SpotlightKind
import tv.lounge.core.StageAction
import tv.lounge.core.StageSpotlight

/** The Stage pictures decoded ahead, and the first spotlight's held for Home to open on. */
class StageArtAheadTest {
    @Test
    fun aStrongTvTakesThemAll() {
        assertEquals(listOf(0, 1, 2, 3), stageArtAhead(4, selected = 2, all = true))
    }

    @Test
    fun otherwiseTheSelectionAndItsNeighboursWithinTheStage() {
        assertEquals(listOf(4, 5, 6), stageArtAhead(8, selected = 5, all = false))
        assertEquals(listOf(0, 1), stageArtAhead(8, selected = 0, all = false))
        assertEquals(listOf(6, 7), stageArtAhead(8, selected = 7, all = false))
        assertEquals(emptyList<Int>(), stageArtAhead(0, selected = 0, all = false))
    }

    @Test
    fun aFramedSpotlightAlsoNeedsItsBackdrop() {
        assertEquals(listOf("/art.webp"), stageArtPaths(spotlight("/art.webp")))
        assertEquals(listOf("/back.webp", "/art.webp"), stageArtPaths(spotlight("/art.webp", "/back.webp", framed = true)))
        assertEquals(listOf("/art.webp"), stageArtPaths(spotlight("/art.webp", framed = true)))
        assertEquals(emptyList<String>(), stageArtPaths(spotlight(null, "/back.webp", framed = true)))
    }

    @Test
    fun theFirstSpotlightsPictureIsHeldUntilAnotherIsFirst() {
        val held = HeldPictures<Any>()
        val a = Any()
        held.keepOnly(listOf("/a"))
        held.took("/a", a)
        held.keepOnly(listOf("/a"))
        assertSame(a, held["/a"])
        held.keepOnly(listOf("/b"))
        assertNull(held["/a"])
        // A late arrival for a picture no longer first is not taken.
        held.took("/a", a)
        held.keepOnly(listOf("/a"))
        assertNull(held["/a"])
    }

    @Test
    fun aNewerPictureForTheSamePathReplacesTheHeldOne() {
        val held = HeldPictures<Any>()
        val before = Any()
        val after = Any()
        held.keepOnly(listOf("/a"))
        held.took("/a", before)
        held.took("/a", after)
        assertSame(after, held["/a"])
    }

    @Test
    fun noFirstSpotlightHoldsNothing() {
        val held = HeldPictures<Any>()
        held.keepOnly(listOf("/a"))
        held.took("/a", Any())
        held.keepOnly(emptyList())
        assertNull(held["/a"])
    }

    private fun spotlight(art: String?, backdrop: String? = null, framed: Boolean = false) = StageSpotlight(
        id = "wn:1", kind = SpotlightKind.CONTENT, category = "Continue watching", title = "The Bear", lines = emptyList(),
        progress = null, artworkPath = art, backdropPath = backdrop, iconPath = null, lightArgb = 0u,
        primary = StageAction(label = "Continue", action = "open:wn:1"), secondary = null, explanation = null,
        framed = framed, artAspect = 0f, glowArgb = emptyList(), focalY = 0.5f, source = "Netflix", sourceIconPath = null,
    )
}
