package tv.lounge.design

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ToastTest {
    @Test
    fun aToastHasItsTimeFromWhenItWasRaisedAndNotFromWhenItWasDrawn() {
        val toasts = ToastController()
        toasts.show("Saved", now = 10_000)
        assertEquals(4_000, toasts.left(4_000, now = 10_000))
        assertEquals(1_500, toasts.left(4_000, now = 12_500))
        // Raised behind a film and first drawn hours later, it has none left.
        assertTrue(toasts.left(4_000, now = 10_000 + 3 * 3_600_000L) <= 0)
        // One that asks for longer is given it.
        toasts.show("Undo", atLeastMs = 8_000, now = 20_000)
        assertEquals(7_000, toasts.left(4_000, now = 21_000))
    }
}
