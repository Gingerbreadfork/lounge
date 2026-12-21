package tv.lounge.platform

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** The offer of Lite mode as this TV keeps it: taken from the TV or the phone, answered for good, and counted per install. */
@RunWith(RobolectricTestRunner::class)
class LiteOfferControlTest {
    private val context = RuntimeEnvironment.getApplication()
    private val platform = AndroidPlatform(context)
    private val prefs = Prefs(context)

    // The preferences file outlives the test, so the setting goes back to Automatic.
    @After
    fun automaticAgain() = runBlocking { prefs.setLiteMode(null) }

    @Test
    fun theOfferTurnsLiteModeOnAndSaysSo() = runBlocking {
        val said = mutableListOf<UiCommand>()
        val listening = CoroutineScope(Dispatchers.Unconfined).launch { platform.commands.collect { said += it } }
        platform.control("lite")
        listening.cancel()
        assertEquals(true, prefs.liteMode.first())
        assertEquals(listOf(UiCommand.Toast("Lite mode is on. To turn it off, go to Settings, then Look")), said)
    }

    @Test
    fun anAnswerIsNotedAtOnceAndHoldsBackOnAutomatic() = runBlocking {
        prefs.setLiteMode(false)
        prefs.setLiteMode(null)
        assertTrue(prefs.liteOfferAnswered())
        assertTrue(LiteOffer.answered(prefs.liteOfferAnswered(), prefs.liteMode.first(), dismissed = false))
    }

    @Test
    fun anUpdateLetsTheDaysGo() = runBlocking {
        val day = 20_000L
        val first = LiteOffer.epoch(1L, "tv:1")
        val updated = LiteOffer.epoch(2L, "tv:1")
        prefs.addLiteFrames(day, 300, 100, first)
        prefs.addLiteFrames(day, 100, 0, first)
        assertEquals(listOf(LiteOffer.Day(day, 400, 100)), prefs.liteDays(first))
        assertEquals(emptyList<LiteOffer.Day>(), prefs.liteDays(updated))
        prefs.addLiteFrames(day, 10, 1, updated)
        assertEquals(listOf(LiteOffer.Day(day, 10, 1)), prefs.liteDays(updated))
        assertEquals(emptyList<LiteOffer.Day>(), prefs.liteDays(first))
    }

    @Test
    fun aSystemIsNotedWhenFirstSeen() = runBlocking {
        assertEquals(100L, prefs.liteSystemSeen("tv:a", nowMs = 100))
        assertEquals(100L, prefs.liteSystemSeen("tv:a", nowMs = 900))
        assertEquals(900L, prefs.liteSystemSeen("tv:b", nowMs = 900))
    }
}
