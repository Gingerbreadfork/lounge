package tv.lounge.platform

import java.time.Instant
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import tv.lounge.core.ZoneChange
import tv.lounge.core.ZoneClock

/** A zone's clock is told as its offset at the start of a span and each change within it. */
class ZoneClocksTest {
    private val day = 86_400_000L
    // The start of 2037, by when every zone's past is long settled.
    private val until = 2_114_380_800_000L

    /** The minutes from UTC that [clock] says hold at [ms]. */
    private fun offsetAt(clock: ZoneClock, ms: Long): Int = clock.changes.lastOrNull { it.atMs <= ms }?.offsetMinutes ?: clock.firstOffsetMinutes

    @Test
    fun new_york_s_clock_changes_twice_a_year() {
        val clock = zoneClockOf("America/New_York", 0, until)!!
        assertEquals(-300, clock.firstOffsetMinutes)
        assertEquals(listOf(ZoneChange(9_961_200_000, -240), ZoneChange(25_682_400_000, -300)), clock.changes.take(2))
        // 14 March and 7 November 2027, at two in the morning there.
        assertTrue(clock.changes.containsAll(listOf(ZoneChange(1_805_007_600_000, -240), ZoneChange(1_825_567_200_000, -300))))
        assertEquals(134, clock.changes.size)
        assertTrue(clock.changes.zipWithNext().all { (earlier, later) -> earlier.atMs < later.atMs && earlier.offsetMinutes != later.offsetMinutes })
    }

    @Test
    fun a_span_that_opens_later_starts_on_the_clock_in_force_then() {
        // From 1 July 2026, in summer time, to the end of 2027.
        val clock = zoneClockOf("America/New_York", 1_782_864_000_000, 1_830_297_600_000)!!
        assertEquals(ZoneClock(-240, listOf(ZoneChange(1_793_512_800_000, -300), ZoneChange(1_805_007_600_000, -240), ZoneChange(1_825_567_200_000, -300))), clock)
    }

    @Test
    fun a_clock_that_never_changes_has_only_its_offset() {
        assertEquals(ZoneClock(540, emptyList()), zoneClockOf("Asia/Tokyo", 0, until))
        assertEquals(ZoneClock(0, emptyList()), zoneClockOf("UTC", 0, until))
        assertEquals(345, zoneClockOf("Asia/Kathmandu", 631_152_000_000, until)!!.firstOffsetMinutes)
    }

    @Test
    fun the_changes_say_what_the_zone_s_own_rules_say() {
        for (zone in listOf("America/New_York", "Australia/Lord_Howe", "Africa/Casablanca", "Pacific/Apia", "Europe/Dublin", "America/St_Johns", "Asia/Tehran", "Antarctica/Troll")) {
            val clock = zoneClockOf(zone, 0, until)
            assertNotNull(zone, clock)
            val rules = ZoneId.of(zone).rules
            var ms = 0L
            while (ms < until) {
                assertEquals("$zone at $ms", Math.floorDiv(rules.getOffset(Instant.ofEpochMilli(ms)).totalSeconds, 60), offsetAt(clock!!, ms))
                ms += 17 * day + 3_600_000
            }
            // Either side of each change, to the millisecond.
            for (change in clock!!.changes) {
                assertEquals("$zone from ${change.atMs}", rules.getOffset(Instant.ofEpochMilli(change.atMs)).totalSeconds.floorDiv(60), change.offsetMinutes)
                assertEquals("$zone until ${change.atMs}", rules.getOffset(Instant.ofEpochMilli(change.atMs - 1)).totalSeconds.floorDiv(60), offsetAt(clock, change.atMs - 1))
            }
        }
    }

    @Test
    fun only_a_name_the_data_has_is_answered_for() {
        for (name in listOf("", "Nowhere/Known", "america/new_york", "UTC+5", "GMT+05:00", "+05:00", "../etc/passwd", "America/New_York ", "Eastern Standard Time")) {
            assertNull(name, zoneClockOf(name, 0, until))
        }
    }

    @Test
    fun android_s_own_names_for_zones_are_not_answered_for() {
        // What a TV's data may hold beside the database's names.
        val known = setOf("America/New_York", "Asia/Calcutta", "Japan", "EST5EDT", "EST", "MST", "HST", "BST", "PST", "IST", "AST", "SystemV/AST4", "SystemV/EST5EDT", "Etc/Unknown")
        val answered = known.filter { isDatabaseName(it, known) }
        assertEquals(listOf("America/New_York", "Asia/Calcutta", "Japan", "EST5EDT", "EST", "MST", "HST"), answered)
        assertFalse(isDatabaseName("Europe/Paris", known))
        // Whether or not this machine's data has them.
        for (name in listOf("BST", "AST", "ART", "SST", "IST", "PST", "SystemV/AST4", "Etc/Unknown")) {
            assertNull(name, zoneClockOf(name, 0, until))
        }
    }

    @Test
    fun a_span_with_too_many_changes_is_not_answered_for() {
        assertNull(zoneClockOf("America/New_York", 0, Long.MAX_VALUE))
        assertNotNull(zoneClockOf("Asia/Tokyo", 0, Long.MAX_VALUE))
    }
}
