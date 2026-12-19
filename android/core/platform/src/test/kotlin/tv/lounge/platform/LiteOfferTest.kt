package tv.lounge.platform

import androidx.profileinstaller.ProfileVerifier.CompilationStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import tv.lounge.platform.LiteOffer.Day

class LiteOfferTest {
    private val second = 1_000_000_000L
    private val minute = 60 * second
    private val today = 20_000L

    private fun slowDay(day: Long) = Day(day, 300, 100)
    private fun fastDay(day: Long) = Day(day, 300, 10)

    @Test
    fun `a frame counts within a second after a key and not before frames count`() {
        val key = 300 * second
        val from = 200 * second
        assertTrue(LiteOffer.counted(key, key, from))
        assertTrue(LiteOffer.counted(key + second, key, from))
        assertFalse(LiteOffer.counted(key + second + 1, key, from))
        assertFalse(LiteOffer.counted(key - 1, key, from))
        assertFalse(LiteOffer.counted(key, null, from))
        assertFalse(LiteOffer.counted(key, key, key + 1))
    }

    @Test
    fun `frames count only once the process, the return and the TV's own start have settled`() {
        val long = 60 * minute
        // Long after everything: the return to the front decides.
        assertEquals(1_003 * second, LiteOffer.countsFrom(startedNs = 0, frontNs = 1_000 * second, nowNs = 1_000 * second, sinceBootNs = long))
        // A process just started.
        assertEquals(510 * second, LiteOffer.countsFrom(startedNs = 500 * second, frontNs = 500 * second, nowNs = 500 * second, sinceBootNs = long))
        // A TV switched on a minute ago waits the rest of its five minutes.
        assertEquals(1_000 * second + 4 * minute, LiteOffer.countsFrom(startedNs = 0, frontNs = 1_000 * second, nowNs = 1_000 * second, sinceBootNs = minute))
    }

    @Test
    fun `a frame is slow past twice the refresh interval`() {
        val interval = 16_666_667L
        assertFalse(LiteOffer.slow(2 * interval, interval))
        assertTrue(LiteOffer.slow(2 * interval + 1, interval))
    }

    @Test
    fun `what is counted is saved rarely while Lounge stays in front`() {
        assertFalse(LiteOffer.saveDue(nowNs = 29 * minute, savedNs = 0))
        assertTrue(LiteOffer.saveDue(nowNs = 30 * minute, savedNs = 0))
    }

    @Test
    fun `only a Lounge Android has compiled counts`() {
        assertTrue(LiteOffer.compiled(CompilationStatus.RESULT_CODE_COMPILED_WITH_PROFILE, true))
        assertTrue(LiteOffer.compiled(CompilationStatus.RESULT_CODE_COMPILED_WITH_PROFILE_NON_MATCHING, true))
        assertFalse(LiteOffer.compiled(CompilationStatus.RESULT_CODE_COMPILED_WITH_PROFILE, false))
        assertFalse(LiteOffer.compiled(CompilationStatus.RESULT_CODE_PROFILE_ENQUEUED_FOR_COMPILATION, false))
        assertFalse(LiteOffer.compiled(CompilationStatus.RESULT_CODE_NO_PROFILE_INSTALLED, false))
        assertFalse(LiteOffer.compiled(CompilationStatus.RESULT_CODE_ERROR_UNSUPPORTED_API_VERSION, false))
        assertFalse(LiteOffer.compiled(CompilationStatus.RESULT_CODE_ERROR_NO_PROFILE_EMBEDDED, false))
        assertFalse(LiteOffer.watching(setting = null, autoLite = false, answered = false, compiled = false, settled = true))
        assertTrue(LiteOffer.watching(setting = null, autoLite = false, answered = false, compiled = true, settled = true))
    }

    @Test
    fun `a day is slow with enough frames and a quarter of them slow`() {
        assertTrue(LiteOffer.slowDay(Day(today, 200, 50)))
        assertFalse(LiteOffer.slowDay(Day(today, 200, 49)))
        assertFalse(LiteOffer.slowDay(Day(today, 199, 199)))
        assertFalse(LiteOffer.slowDay(Day(today, 0, 0)))
    }

    @Test
    fun `a TV that keeps up is never offered`() {
        val days = (0 until 14).map { fastDay(today - it) }
        assertFalse(LiteOffer.due(days, today, setting = null, autoLite = false, answered = false))
    }

    @Test
    fun `one bad day is not enough`() {
        assertFalse(LiteOffer.due(listOf(slowDay(today)), today, setting = null, autoLite = false, answered = false))
        assertFalse(LiteOffer.due(listOf(slowDay(today), slowDay(today - 1)), today, setting = null, autoLite = false, answered = false))
    }

    @Test
    fun `three bad days within two weeks bring the offer`() {
        val days = listOf(slowDay(today - 13), fastDay(today - 5), slowDay(today - 4), slowDay(today))
        assertTrue(LiteOffer.due(days, today, setting = null, autoLite = false, answered = false))
    }

    @Test
    fun `three bad days spread over a month do not`() {
        val days = listOf(slowDay(today - 28), slowDay(today - 14), slowDay(today))
        assertFalse(LiteOffer.due(days, today, setting = null, autoLite = false, answered = false))
    }

    @Test
    fun `an update of Lounge or of the system lets the days go`() {
        val days = listOf(slowDay(today - 2), slowDay(today - 1), slowDay(today))
        val before = LiteOffer.epoch(111, "tcl/tv:9/1")
        assertEquals(days, LiteOffer.kept(days, before, LiteOffer.epoch(111, "tcl/tv:9/1")))
        assertEquals(emptyList<Day>(), LiteOffer.kept(days, before, LiteOffer.epoch(222, "tcl/tv:9/1")))
        assertEquals(emptyList<Day>(), LiteOffer.kept(days, before, LiteOffer.epoch(111, "tcl/tv:9/2")))
        assertEquals(emptyList<Day>(), LiteOffer.kept(days, null, before))
        assertFalse(LiteOffer.due(LiteOffer.kept(days, before, LiteOffer.epoch(222, "tcl/tv:9/1")), today, setting = null, autoLite = false, answered = false))
    }

    @Test
    fun `a new system is noted when first seen and kept from then`() {
        assertEquals(500L, LiteOffer.firstSeen(null, null, "tcl/tv:9/1", nowMs = 500))
        assertEquals(100L, LiteOffer.firstSeen("tcl/tv:9/1", 100, "tcl/tv:9/1", nowMs = 500))
        assertEquals(500L, LiteOffer.firstSeen("tcl/tv:9/1", 100, "tcl/tv:9/2", nowMs = 500))
        assertEquals(500L, LiteOffer.firstSeen("tcl/tv:9/1", null, "tcl/tv:9/1", nowMs = 500))
    }

    @Test
    fun `nothing counts until days after an update of Lounge or the system`() {
        val day = 24 * 60 * 60_000L
        val settle = LiteOffer.SETTLE_MS
        assertFalse(LiteOffer.settled(nowMs = settle - 1, installedMs = 0, systemSeenMs = 0))
        assertTrue(LiteOffer.settled(nowMs = settle, installedMs = 0, systemSeenMs = 0))
        // A system first seen a day ago holds back a Lounge installed long before.
        assertFalse(LiteOffer.settled(nowMs = 100 * day, installedMs = 0, systemSeenMs = 99 * day))
        // A Lounge updated a day ago is held back on a system seen long before.
        assertFalse(LiteOffer.settled(nowMs = 100 * day, installedMs = 99 * day, systemSeenMs = 0))
        // A clock behind the update never counts as settled.
        assertFalse(LiteOffer.settled(nowMs = 0, installedMs = 10 * day, systemSeenMs = 0))
        assertFalse(LiteOffer.watching(setting = null, autoLite = false, answered = false, compiled = true, settled = false))
    }

    @Test
    fun `no offer while Lite mode is on or set by hand, or once answered`() {
        val days = listOf(slowDay(today - 2), slowDay(today - 1), slowDay(today))
        assertTrue(LiteOffer.due(days, today, setting = null, autoLite = false, answered = false))
        assertFalse(LiteOffer.due(days, today, setting = null, autoLite = true, answered = false))
        assertFalse(LiteOffer.due(days, today, setting = true, autoLite = false, answered = false))
        assertFalse(LiteOffer.due(days, today, setting = false, autoLite = false, answered = false))
        assertFalse(LiteOffer.due(days, today, setting = null, autoLite = false, answered = true))
        assertFalse(LiteOffer.watching(setting = null, autoLite = false, answered = true, compiled = true, settled = true))
    }

    @Test
    fun `an answer holds after Lite mode goes back to Automatic or the layout is reset`() {
        assertFalse(LiteOffer.answered(noted = false, setting = null, dismissed = false))
        assertTrue(LiteOffer.answered(noted = false, setting = true, dismissed = false))
        assertTrue(LiteOffer.answered(noted = false, setting = false, dismissed = false))
        // Noted when Lite mode was set, then set back to Automatic.
        assertTrue(LiteOffer.answered(noted = true, setting = null, dismissed = false))
        // Dismissed, which the core keeps apart from the layout.
        assertTrue(LiteOffer.answered(noted = false, setting = null, dismissed = true))
    }

    @Test
    fun `frames add up within a day and old days are let go`() {
        var days = LiteOffer.added(emptyList(), today - 14, 500, 400)
        days = LiteOffer.added(days, today, 120, 30)
        days = LiteOffer.added(days, today, 80, 20)
        assertEquals(listOf(Day(today, 200, 50)), days)
        assertTrue(LiteOffer.slowDay(days.single()))
    }

    @Test
    fun `days are kept as text and read back, passing over what is unreadable`() {
        val days = listOf(Day(today - 1, 250, 70), Day(today, 3, 0))
        assertEquals(days, LiteOffer.read(LiteOffer.written(days)))
        assertEquals(listOf(Day(today, 3, 0)), LiteOffer.read("junk;1:2;${today}:3:0;x:y:z"))
        assertEquals(emptyList<Day>(), LiteOffer.read(null))
    }
}
