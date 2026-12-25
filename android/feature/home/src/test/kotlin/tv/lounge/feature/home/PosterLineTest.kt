package tv.lounge.feature.home

import org.junit.Assert.assertEquals
import org.junit.Test
import tv.lounge.core.TileKind

/** The line under a focused poster says which season or episode it is, and a film's is its title (DESIGN.md §7.1). */
class PosterLineTest {
    private fun poster(title: String, subtitle: String?, part: Boolean) = testTile("t", title, subtitle, TileKind.POSTER).copy(part = part)

    @Test
    fun aSeasonOrAnEpisodeSaysWhichItIs() {
        assertEquals("Season 2", posterLine(poster("Arcane", "Season 2", part = true)))
        assertEquals("S2 E4, Honeydew", posterLine(poster("The Bear", "S2 E4, Honeydew", part = true)))
    }

    @Test
    fun onlyAScriptWrittenWithoutSpacesWrapsBetweenItsLetters() {
        assertEquals(listOf(true, true, true, true), listOf("転生したらスライムだった件", "鬼滅の刃", "사랑의불시착", "ฉลาดเกมส์โกง").map { it.wrapsBetweenLetters() })
        assertEquals(listOf(false, false, false, false), listOf("channel-9-newcastle", "Über.Film.2024.mkv", "Броненосец", "المسلسل").map { it.wrapsBetweenLetters() })
    }

    @Test
    fun aFilmOrAShowKeepsToItsTitle() {
        assertEquals("Charade", posterLine(poster("Charade", "1963", part = false)))
        assertEquals("Arcane", posterLine(poster("Arcane", null, part = true)))
    }
}
