package tv.lounge.platform

import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.After
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** The themes a person makes: keeping them, using one, and what a backup and a paired phone may do with them. */
@RunWith(RobolectricTestRunner::class)
class PrefsOwnThemesTest {
    private val prefs = Prefs(RuntimeEnvironment.getApplication())
    private val sea = Prefs.OwnTheme("1", "Sea", "Cyan.Rich.Dark.Amber.Bright")
    private val cave = Prefs.OwnTheme("2", "Cave", "Grey.Soft.Black.White.Soft")

    private fun now() = runBlocking { prefs.all.first() }

    // The store outlives a test, so each one starts and ends with no themes of the person's own.
    @Before
    @After
    fun noThemes() = runBlocking {
        now().ownThemes.forEach { prefs.deleteOwnTheme(it.id) }
        prefs.setTheme(Prefs.Theme.Dusk)
    }

    @Test
    fun aThemeIsKeptUsedChangedAndDeleted() = runBlocking {
        assertEquals(emptyList<Prefs.OwnTheme>(), now().ownThemes)
        assertTrue(prefs.addOwnTheme(sea))
        assertTrue(prefs.addOwnTheme(cave, use = true))
        // An id is one theme's alone.
        assertFalse(prefs.addOwnTheme(sea.copy(name = "Another sea")))
        assertEquals(listOf(sea, cave), now().ownThemes)
        assertEquals(cave, now().ownTheme)

        // A change keeps the theme's place and leaves the one in use in use.
        val bluer = sea.copy(room = "Blue.Rich.Dark.Amber.Bright")
        assertTrue(prefs.changeOwnTheme("1") { it.copy(room = bluer.room) })
        assertEquals(listOf(bluer, cave), now().ownThemes)
        assertEquals(cave, now().ownTheme)

        prefs.useOwnTheme("1")
        assertEquals(bluer, now().ownTheme)
        prefs.useOwnTheme("7")
        assertEquals(bluer, now().ownTheme)

        // A built-in theme takes its place, and the person's themes stay.
        prefs.setTheme(Prefs.Theme.Opera)
        assertNull(now().ownTheme)
        assertEquals(Prefs.Theme.Opera, now().theme)
        assertEquals(2, now().ownThemes.size)

        // Deleting the theme in use gives the built-in one last chosen back.
        prefs.useOwnTheme("2")
        assertTrue(prefs.deleteOwnTheme("2"))
        assertNull(now().ownTheme)
        assertEquals(Prefs.Theme.Opera, now().theme)
        assertEquals(listOf(bluer), now().ownThemes)
    }

    @Test
    fun aNameIsTidiedAndAnEmptyOneIsNotTaken() = runBlocking {
        assertTrue(prefs.addOwnTheme(sea.copy(name = "  The\tsea\nat night  ")))
        assertEquals("Theseaat night", now().ownThemes.single().name)
        assertTrue(prefs.changeOwnTheme("1") { it.copy(name = "   ") })
        assertEquals("Theseaat night", now().ownThemes.single().name)
        assertTrue(prefs.changeOwnTheme("1") { it.copy(name = "x".repeat(80)) })
        assertEquals(Prefs.OwnTheme.MAX_NAME, now().ownThemes.single().name.length)
        // A name is cut between whole characters, so the picture at the cut goes whole or not at all.
        val wave = String(Character.toChars(0x1F30A))
        assertTrue(prefs.changeOwnTheme("1") { it.copy(name = "y".repeat(31) + wave + wave) })
        assertEquals("y".repeat(31) + wave, now().ownThemes.single().name)
        assertTrue(prefs.changeOwnTheme("1") { it.copy(name = "Half" + wave.take(1)) })
        assertEquals("Half", now().ownThemes.single().name)
        // A new theme needs a name, and a room that reads as one. A change that leaves no room is not kept.
        assertFalse(prefs.addOwnTheme(Prefs.OwnTheme("3", " ", sea.room)))
        assertFalse(prefs.addOwnTheme(Prefs.OwnTheme("3", "Odd", "Cyan Rich")))
        assertFalse(prefs.changeOwnTheme("1") { it.copy(room = "Cyan Rich") })
        // A room of any colour carries four numbers after its words, and not fewer.
        assertFalse(prefs.changeOwnTheme("1") { it.copy(room = "Picked.Rich.Dark.Picked.Bright.215.45") })
        assertTrue(prefs.changeOwnTheme("1") { it.copy(room = "Picked.Rich.Dark.Picked.Bright.215.45.30.80") })
        assertTrue(prefs.changeOwnTheme("1") { it.copy(room = sea.room) })
        assertEquals(sea.room, now().ownThemes.single().room)
        assertEquals(1, now().ownThemes.size)
    }

    @Test
    fun aChangeIsMadeToTheThemeAsItIsKept() = runBlocking {
        prefs.addOwnTheme(sea)
        // Two changes that each began from the same sight of the theme both hold.
        assertTrue(prefs.changeOwnTheme("1") { it.copy(room = it.room.replace("Cyan", "Blue")) })
        assertTrue(prefs.changeOwnTheme("1") { it.copy(room = it.room.replace("Amber", "Pink")) })
        assertTrue(prefs.changeOwnTheme("1") { it.copy(name = "Night sea") })
        assertEquals(Prefs.OwnTheme("1", "Night sea", "Blue.Rich.Dark.Pink.Bright"), now().ownThemes.single())
        // A change cannot give the theme another id, and one to a theme that is gone brings nothing back.
        assertTrue(prefs.changeOwnTheme("1") { it.copy(id = "5") })
        assertEquals("1", now().ownThemes.single().id)
        prefs.deleteOwnTheme("1")
        assertFalse(prefs.changeOwnTheme("1") { it.copy(name = "Back again") })
        assertEquals(emptyList<Prefs.OwnTheme>(), now().ownThemes)
    }

    @Test
    fun theThemeAskAiMadeIsNotedUntilThePersonChangesItOrItGoes() = runBlocking {
        prefs.addOwnTheme(sea)
        prefs.addOwnTheme(cave, use = true, byAsk = true)
        assertEquals("2", now().askTheme)
        // Ask AI changing it again leaves it Ask AI's, and the person changing it makes it theirs.
        prefs.changeOwnTheme("2", byAsk = true) { it.copy(name = "Deep cave") }
        assertEquals("2", now().askTheme)
        prefs.changeOwnTheme("1") { it.copy(name = "Night sea") }
        assertEquals("2", now().askTheme)
        prefs.changeOwnTheme("2") { it.copy(name = "My cave") }
        assertNull(now().askTheme)
        // One that is deleted, or replaced by the themes of a backup, is noted no longer.
        prefs.addOwnTheme(sea.copy(id = "3"), byAsk = true)
        assertEquals("3", now().askTheme)
        prefs.deleteOwnTheme("3")
        assertNull(now().askTheme)
        prefs.addOwnTheme(sea.copy(id = "3"), byAsk = true)
        prefs.restore(mapOf("own_themes" to "3\tCyan.Rich.Dark.Amber.Bright\tFrom a file"))
        assertNull(now().askTheme)
    }

    @Test
    fun thereIsRoomForEightAndNoMore() = runBlocking {
        repeat(Prefs.OwnTheme.MOST) { n ->
            val id = Prefs.OwnTheme.freeId(now().ownThemes)
            assertEquals((n + 1).toString(), id)
            assertTrue(prefs.addOwnTheme(sea.copy(id = id!!, name = "Theme $id")))
        }
        assertNull(Prefs.OwnTheme.freeId(now().ownThemes))
        assertFalse(prefs.addOwnTheme(sea.copy(id = "9", name = "One too many")))
        assertEquals(Prefs.OwnTheme.MOST, now().ownThemes.size)
        // A place freed in the middle is the next one given.
        prefs.deleteOwnTheme("3")
        assertEquals("3", Prefs.OwnTheme.freeId(now().ownThemes))
    }

    @Test
    fun aBackupCarriesTheThemesAndTheOneInUse() = runBlocking {
        prefs.addOwnTheme(sea)
        prefs.addOwnTheme(cave, use = true)
        val backup = prefs.exported()
        assertEquals("own:2", backup["theme"])
        assertEquals("1\tCyan.Rich.Dark.Amber.Bright\tSea\n2\tGrey.Soft.Black.White.Soft\tCave", backup["own_themes"])

        prefs.deleteOwnTheme("1")
        prefs.deleteOwnTheme("2")
        prefs.setTheme(Prefs.Theme.Hearth)
        assertEquals("Hearth", prefs.exported()["theme"])
        assertEquals("", prefs.exported()["own_themes"])

        prefs.restore(backup)
        assertEquals(listOf(sea, cave), now().ownThemes)
        assertEquals(cave, now().ownTheme)
        // The built-in theme under it is the TV's own, which the file does not name.
        assertEquals(Prefs.Theme.Hearth, now().theme)
    }

    @Test
    fun aRestoreTakesOnlyThemesThatReadAsThemes() = runBlocking {
        prefs.addOwnTheme(sea, use = true)
        for (bad in listOf("1\tCyan.Rich\tSea", "1\tCyan.Rich.Dark.Amber.Bright", "one two\tCyan.Rich.Dark.Amber.Bright\tSea", "1\tCyan.Rich.Dark.Amber.Bright\tA\n1\tCyan.Rich.Dark.Amber.Bright\tB", (1..9).joinToString("\n") { "$it\tCyan.Rich.Dark.Amber.Bright\tT" })) {
            prefs.restore(mapOf("own_themes" to bad))
            assertEquals(bad, listOf(sea), now().ownThemes)
        }
        // A theme that is not there cannot be put in use, and a name that is no theme changes nothing.
        prefs.restore(mapOf("theme" to "own:5"))
        assertEquals(sea, now().ownTheme)
        prefs.restore(mapOf("theme" to "Neon"))
        assertEquals(sea, now().ownTheme)
        // A file whose themes leave out the one in use takes it out of use.
        prefs.restore(mapOf("own_themes" to "2\tGrey.Soft.Black.White.Soft\tCave"))
        assertNull(now().ownTheme)
        assertEquals(listOf(cave), now().ownThemes)
        // A file from a TV with no themes of its own leaves this TV's as they are.
        prefs.restore(mapOf("own_themes" to ""))
        assertEquals(listOf(cave), now().ownThemes)
    }

    @Test
    fun aPhoneChoosesAmongBuiltInThemesAndThePersonsOwn() = runBlocking {
        prefs.addOwnTheme(sea)
        prefs.restore(mapOf("theme" to "own:1"))
        assertEquals(sea, now().ownTheme)
        prefs.restore(mapOf("theme" to "Marquee"))
        assertNull(now().ownTheme)
        assertEquals(Prefs.Theme.Marquee, now().theme)
    }
}
