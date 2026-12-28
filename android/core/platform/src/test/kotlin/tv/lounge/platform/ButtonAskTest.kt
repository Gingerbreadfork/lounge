package tv.lounge.platform

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ButtonAskTest {
    @Test
    fun anIntentAloneOrOneUsedOrOldStartsNoListening() {
        assertFalse(ListenAsk.take(5_000))
        ListenAsk.note(5_000)
        assertTrue(ListenAsk.take(7_000))
        // The same intent handed to a rebuilt screen.
        assertFalse(ListenAsk.take(8_000))
        ListenAsk.note(9_000)
        assertFalse(ListenAsk.take(9_000 + 60_000))
    }

    @Test
    fun oneButtonsAskingIsNotTakenForAnothers() {
        AllAppsAsk.note(5_000)
        assertFalse(ListenAsk.take(6_000))
        assertTrue(AllAppsAsk.take(6_000))
        assertFalse(AllAppsAsk.take(7_000))
    }
}
