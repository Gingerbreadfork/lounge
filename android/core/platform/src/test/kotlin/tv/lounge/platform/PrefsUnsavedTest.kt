package tv.lounge.platform

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.emptyPreferences
import java.io.IOException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** A TV with no room to save a setting goes on running, and tells the person what they chose was not kept. */
@RunWith(RobolectricTestRunner::class)
class PrefsUnsavedTest {
    private object Full : DataStore<Preferences> {
        override val data: Flow<Preferences> = flowOf(emptyPreferences())
        override suspend fun updateData(transform: suspend (t: Preferences) -> Preferences): Preferences {
            transform(emptyPreferences())
            throw IOException("No space left on device")
        }
    }

    private val prefs = Prefs(RuntimeEnvironment.getApplication(), Full)

    @Test
    fun aChoiceThatIsNotSavedIsToldAndStaysAsItWas() = runBlocking {
        var told = 0
        val hearing = launch(start = CoroutineStart.UNDISPATCHED) { Prefs.unsaved.collect { told++ } }
        prefs.setShowClock(false)
        yield()
        assertEquals(1, told)
        assertTrue(prefs.all.first().showClock)
        // What Lounge notes for itself is nothing the person chose, so nothing is said of it.
        prefs.setKidsHeld(true)
        prefs.addKidsHeld(listOf("tv.a"))
        prefs.setBundledPluginsStamp(5)
        yield()
        assertEquals(1, told)
        assertFalse(prefs.setHoldHints(false))
        hearing.cancel()
    }

    /** Whoever asked for a restore says why it failed, on the TV or the phone. */
    @Test
    fun aRestoreThatIsNotSavedFails() {
        assertThrows(IOException::class.java) { runBlocking { prefs.restore(mapOf("theme" to "Dusk")) } }
    }
}
