package tv.lounge.feature.home.ask

import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.core.LayoutCommand
import tv.lounge.design.OwnRoom
import tv.lounge.feature.home.ownRoom
import tv.lounge.platform.Prefs

/** What Ask AI does to the home's themes, against the settings a TV keeps. */
@RunWith(RobolectricTestRunner::class)
class AskHomeTest {
    private val context = ApplicationProvider.getApplicationContext<android.content.Context>()
    private val prefs = Prefs(context)
    private val ran = ArrayList<LayoutCommand>()
    private val home = LoungeAskHome(prefs, context.resources, stage = true, command = { ran += it }, kidsMode = { "Choose the apps for Kids mode first." })
    private val forest = OwnRoom(OwnRoom.Walls.Green, OwnRoom.Strength.Soft, OwnRoom.Depth.Dark, OwnRoom.Lamp.Lime, OwnRoom.Glow.Soft)

    private fun now() = runBlocking { prefs.all.first() }

    @Before
    @After
    fun noThemes() = runBlocking {
        now().ownThemes.forEach { prefs.deleteOwnTheme(it.id) }
        prefs.setTheme(Prefs.Theme.Dusk)
    }

    @Test
    fun aThemeIsUsedByTheNameTheScreenGivesIt() = runBlocking {
        prefs.addOwnTheme(Prefs.OwnTheme("1", "Cabin", OwnRoom().spec))
        assertEquals(listOf("Dusk", "House"), home.themes().take(2))
        assertEquals("Cabin", home.themes().last())
        assertEquals("Green room", home.useTheme("green room"))
        assertEquals(Prefs.Theme.GreenRoom, now().theme)
        assertEquals("High contrast", home.useTheme("HighContrast"))
        assertEquals("Cabin", home.useTheme("cabin"))
        assertEquals("1", now().ownTheme?.id)
        assertNull(home.useTheme("Neon"))
        assertEquals("1", now().ownTheme?.id)
    }

    @Test
    fun askAiChangesOnlyTheThemeItMadeAndOnlyWhileItIsInUse() = runBlocking {
        val cabin = Prefs.OwnTheme("1", "Cabin", OwnRoom(walls = OwnRoom.Walls.Orange).spec)
        prefs.addOwnTheme(cabin, use = true)
        // A theme the person made is left as it is, and a new one is kept beside it.
        assertEquals("Forest", home.makeTheme(forest, "Forest"))
        assertEquals(listOf(cabin, Prefs.OwnTheme("2", "Forest", forest.spec)), now().ownThemes)
        assertEquals("2", now().ownTheme?.id)
        // Its own theme is changed where it is, with a new name where one is given.
        val darker = forest.copy(depth = OwnRoom.Depth.Black)
        assertEquals("Forest", home.makeTheme(darker, null))
        assertEquals("Deep forest", home.makeTheme(darker, "Deep forest"))
        assertEquals(listOf(cabin, Prefs.OwnTheme("2", "Deep forest", darker.spec)), now().ownThemes)
        assertEquals(darker, home.room())
        // With another theme in use, the next one made is new again.
        prefs.setTheme(Prefs.Theme.Opera)
        assertEquals("My theme 3", home.makeTheme(forest, null))
        assertEquals(3, now().ownThemes.size)
        assertEquals(forest, now().ownTheme?.ownRoom())
    }

    @Test
    fun aThemeThePersonHasChangedSinceIsTheirs() = runBlocking {
        assertEquals("Forest", home.makeTheme(forest, "Forest"))
        // A change made in Settings, as the sheet makes it.
        prefs.changeOwnTheme("1") { it.copy(room = forest.copy(lamp = OwnRoom.Lamp.Pink).spec) }
        assertNull(now().askTheme)
        assertEquals("Beach", home.makeTheme(OwnRoom(walls = OwnRoom.Walls.Cyan), "Beach"))
        assertEquals(listOf("Forest", "Beach"), now().ownThemes.map { it.name })
        assertEquals(OwnRoom.Lamp.Pink, now().ownThemes.first().ownRoom().lamp)
    }

    @Test
    fun whenEveryPlaceIsTakenNoThemeIsMadeAndNoneIsLost() = runBlocking {
        repeat(Prefs.OwnTheme.MOST) { n -> prefs.addOwnTheme(Prefs.OwnTheme((n + 1).toString(), "Theme ${n + 1}", OwnRoom().spec), use = n == 0) }
        val before = now().ownThemes
        assertNull(home.makeTheme(forest, "Forest"))
        assertEquals(before, now().ownThemes)
    }

    @Test
    fun aNewThemeStartsFromTheOneInUse() = runBlocking {
        assertEquals(OwnRoom.nearest(tv.lounge.design.LoungeColors.Dusk), home.room())
        prefs.addOwnTheme(Prefs.OwnTheme("1", "Cabin", forest.spec), use = true)
        assertEquals(forest, home.room())
    }

    @Test
    fun kidsModeThatDoesNotStartSaysWhy() {
        val refused = runCatching { runBlocking { home.startKids() } }.exceptionOrNull()
        assertEquals("Choose the apps for Kids mode first.", refused?.message)
    }
}
