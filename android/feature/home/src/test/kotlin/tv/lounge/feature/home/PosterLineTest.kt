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
    fun textIsCutAtItsSpacesAndBesideLettersOfAScriptWithNone() {
        fun cuts(text: String) = cutPlaces(text).map { text.substring(0, it) }
        assertEquals(listOf("The", "The long"), cuts("The long night"))
        assertEquals(listOf("Долгая"), cuts("Долгая ночь"))
        assertEquals(listOf("겨울"), cuts("겨울 연가"))
        assertEquals(listOf("BBC", "BBC ", "BBC 地", "BBC 地球"), cuts("BBC 地球HD"))
        // Thai, Lao, Khmer and Burmese are cut at their spaces alone, since a cut elsewhere can split a syllable.
        for (text in listOf("ห้องน้ำที่บ้าน", "ຫ້ອງນ້ຳ", "ខ្មែរ", "မြန်မာ")) assertEquals(text, emptyList<String>(), cuts(text))
        assertEquals(listOf("ห้อง"), cuts("ห้อง น้ำ"))
        assertEquals(listOf("か\u3099"), cuts("か\u3099く"))
        assertEquals(listOf("", "Jellyfin", "服", "务", "器"), listOf("") + wholeRuns("Jellyfin 服务器").filter { it.isNotEmpty() })
        assertEquals(listOf("Sound", "output"), wholeRuns("Sound output"))
    }

    @Test
    fun aCutEndsWithNoMarkThatLeadsOn() {
        for (opening in "（《〈「『【〔“‘，：") assertEquals("庆余年 第二季", trimCut("庆余年 第二季$opening"))
        assertEquals(listOf("das Lied „Heimat“", "one, two"), listOf("das Lied „Heimat“ ", "one, two, –").map(::trimCut))
    }

    @Test
    fun oneCharacterIsEnoughToLookForOnlyInChinese() {
        assertEquals(listOf(true, true, false, false, false, false), listOf("家", "ab", "a", "の", "ท", "").map(::isEnoughToFind))
    }

    @Test
    fun aChineseCharacterTakesTheRoomOfTwoLetters() {
        assertEquals(listOf(4, 6, 8, 12), listOf("Zoë…", "Ночь90", "地球脉动", "BBC 地球，好").map(::lineLength))
    }

    @Test
    fun aFilmOrAShowKeepsToItsTitle() {
        assertEquals("Charade", posterLine(poster("Charade", "1963", part = false)))
        assertEquals("Arcane", posterLine(poster("Arcane", null, part = true)))
    }
}
